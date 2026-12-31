// Taiwan public-works online valuation & payment platform
// （台灣公共工程線上估驗請款平台）.
//
// Exact-money design (the "one extra dollar" 防多一元 problem):
//   * All money is integer TWD yuan, computed with i128. No f64 anywhere
//     in the money path.
//   * Quantity is fixed-point with 4 decimals (scaled x10^4), unit price
//     fixed-point with 2 decimals (scaled x10^2), percent x10^4.
//   * Each line amount = round-half-up(qty x price) to whole yuan, and
//     every total is the SUM OF THE ROUNDED LINES. Totals are never
//     recomputed from aggregate quantity, so the displayed lines always
//     add up to the displayed total. The raw (unrounded) total and its
//     difference from the line-sum are reported so a 1-yuan rounding
//     difference is explicit, never hidden.
//
// Valuation formula (Railway Bureau 估驗請款計價單 format, see README):
//   H = C + D - E - F - G
//   C valuation amount (direct + indirect + 5% VAT), D price-index
//   adjustment, E deductions, F retainage on (C+D-E), G advance-payment
//   recovery (proportional between 20% and 80% completion).
//
// Design references only (no code copied): constructelligence-lab/
// construction-mcp (pay-app error checks), os-construction/
// construction-calcs (retainage / G702 formulas), KaiserIIII/
// construction-cost-analyzer (BOQ structure). Taiwan PCCES BOQ fields:
// 項次/項目及說明/單位/數量/單價/複價/備註（PCCES編碼）.

#[cfg(feature = "mimalloc")]
service_core::define_global_allocator!();

use axum::{
    extract::DefaultBodyLimit,
    http::StatusCode,
    response::{Html, IntoResponse, Json},
    routing::{get, post},
    Router,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::net::SocketAddr;

const INDEX: &str = include_str!("index.html");
const MAX_BODY: usize = 4 * 1024 * 1024;
const MAX_ITEMS: usize = 5000;

// ---------------- exact fixed-point arithmetic ----------------

/// Round numer/denom (denom > 0) half away from zero （四捨五入）.
fn round_div(numer: i128, denom: i128) -> i128 {
    debug_assert!(denom > 0);
    let a = numer.abs();
    let q = (2 * a + denom) / (2 * denom);
    if numer < 0 { -q } else { q }
}

/// Parse a decimal string into an integer scaled by 10^scale.
/// Returns (scaled value, number of decimal places present in the input).
/// Extra decimals beyond `scale` are rounded half-up (caller warns).
/// Accepts thousands separators, $, spaces, full-width digits/dots,
/// and accounting parentheses for negatives.
fn parse_scaled(s: &str, scale: u32) -> Result<(i128, usize), String> {
    let mut t: String = s
        .trim()
        .chars()
        .map(|c| match c {
            '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32).unwrap(),
            '．' | '。' => '.',
            '，' | ',' => ',',
            '－' | '−' => '-',
            other => other,
        })
        .collect();
    t.retain(|c| !matches!(c, ',' | '$' | ' ' | '\t' | '元' | '%'));
    if t.is_empty() || t == "-" || t == "." {
        return Ok((0, 0));
    }
    let mut neg = false;
    if t.starts_with('(') && t.ends_with(')') {
        neg = true;
        t = t[1..t.len() - 1].to_string();
    }
    if let Some(rest) = t.strip_prefix('-') {
        neg = true;
        t = rest.to_string();
    } else if let Some(rest) = t.strip_prefix('+') {
        t = rest.to_string();
    }
    let (int_part, frac_part) = match t.split_once('.') {
        Some((i, f)) => (i.to_string(), f.to_string()),
        None => (t.clone(), String::new()),
    };
    if int_part.is_empty() && frac_part.is_empty() {
        return Err(format!("invalid number: {s}"));
    }
    if !int_part.chars().all(|c| c.is_ascii_digit())
        || !frac_part.chars().all(|c| c.is_ascii_digit())
    {
        return Err(format!("invalid number: {s}"));
    }
    let decimals = frac_part.len();
    let int_val: i128 = if int_part.is_empty() {
        0
    } else {
        int_part.parse().map_err(|_| format!("number too large: {s}"))?
    };
    let scale_pow = 10i128.pow(scale);
    let mut value = int_val * scale_pow;
    if decimals <= scale as usize {
        if decimals > 0 {
            let frac: i128 = frac_part.parse().unwrap_or(0);
            value += frac * 10i128.pow(scale - decimals as u32);
        }
    } else {
        // keep `scale` digits, round half-up on the remainder
        let keep: i128 = if scale == 0 {
            0
        } else {
            frac_part[..scale as usize].parse().unwrap_or(0)
        };
        let rest = &frac_part[scale as usize..];
        let rest_val: i128 = rest.parse().unwrap_or(0);
        let rest_denom = 10i128.pow(rest.len() as u32);
        value += keep + round_div(rest_val, rest_denom);
    }
    Ok((if neg { -value } else { value }, decimals))
}

fn qty(s: &str) -> Result<(i128, usize), String> {
    parse_scaled(s, 4)
}
fn price(s: &str) -> Result<(i128, usize), String> {
    parse_scaled(s, 2)
}
fn pct(s: &str) -> Result<i128, String> {
    Ok(parse_scaled(s, 4)?.0)
}
fn yuan(s: &str) -> Result<i128, String> {
    Ok(parse_scaled(s, 0)?.0)
}

/// Line amount in whole yuan: round(qty4 x price2 / 10^6).
fn line_amount(qty_scaled: i128, price_scaled: i128) -> i128 {
    round_div(qty_scaled * price_scaled, 1_000_000)
}

/// amount x percent (percent scaled x10^4) -> whole yuan.
fn pct_of(amount: i128, pct_scaled: i128) -> i128 {
    round_div(amount * pct_scaled, 1_000_000)
}

fn fmt_scaled(v: i128, scale: u32) -> String {
    let neg = v < 0;
    let a = v.abs();
    let pow = 10i128.pow(scale);
    let int = a / pow;
    let frac = a % pow;
    let mut s = if scale == 0 {
        format!("{int}")
    } else {
        let f = format!("{:0width$}", frac, width = scale as usize);
        let f = f.trim_end_matches('0');
        if f.is_empty() {
            format!("{int}")
        } else {
            format!("{int}.{f}")
        }
    };
    if neg {
        s.insert(0, '-');
    }
    s
}

fn to_i64(v: i128) -> i64 {
    v.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

// ---------------- data model ----------------

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    #[serde(default)]
    pub no: String, // 項次
    #[serde(default)]
    pub code: String, // PCCES 編碼
    #[serde(default)]
    pub name: String, // 項目及說明
    #[serde(default)]
    pub name_en: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default = "zero_str")]
    pub contract_qty: String,
    #[serde(default = "zero_str")]
    pub unit_price: String,
    /// 複價 as imported from the BOQ, if present (checked, never trusted).
    #[serde(default)]
    pub imported_amount: Option<String>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub note_en: String,
    /// "direct" | "indirect"
    #[serde(default = "direct_str")]
    pub category: String,
    #[serde(default = "zero_str")]
    pub prev_qty: String, // cumulative quantity before this period
    #[serde(default = "zero_str")]
    pub input_qty: String, // this-period or cumulative, per settings.input_mode
}
fn zero_str() -> String {
    "0".into()
}
fn direct_str() -> String {
    "direct".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub project_en: String,
    #[serde(default = "one_str")]
    pub period_no: String,
    #[serde(default)]
    pub period_date: String,
    /// "period" （本期數量） | "cum" （累計數量）
    #[serde(default = "period_str")]
    pub input_mode: String,
    #[serde(default = "eight_str")]
    pub indirect_rate_pct: String,
    #[serde(default = "five_str")]
    pub retainage_pct: String,
    #[serde(default = "five_str")]
    pub tax_pct: String,
    #[serde(default = "zero_str")]
    pub advance_total: String, // yuan
    #[serde(default = "zero_str")]
    pub advance_deducted_prev: String, // yuan already recovered
    #[serde(default = "twenty_str")]
    pub advance_start_pct: String,
    #[serde(default = "eighty_str")]
    pub advance_end_pct: String,
    #[serde(default = "hundred_str")]
    pub index_base: String,
    #[serde(default = "hundred_str")]
    pub index_current: String,
    #[serde(default = "threshold_str")]
    pub index_threshold_pct: String,
    #[serde(default = "zero_str")]
    pub deduction_e: String, // yuan
    #[serde(default)]
    pub price_adj_override: Option<String>, // manual D, yuan
    #[serde(default)]
    pub contract_amount_override: Option<String>, // yuan
    #[serde(default = "zero_str")]
    pub prev_cum_c: String, // cumulative C before this period, yuan
    #[serde(default = "true_bool")]
    pub locked: bool,
}
fn one_str() -> String {
    "1".into()
}
fn period_str() -> String {
    "period".into()
}
fn five_str() -> String {
    "5".into()
}
fn eight_str() -> String {
    "8".into()
}
fn twenty_str() -> String {
    "20".into()
}
fn eighty_str() -> String {
    "80".into()
}
fn hundred_str() -> String {
    "100".into()
}
fn threshold_str() -> String {
    "2.5".into()
}
fn true_bool() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        serde_json::from_str("{}").unwrap()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    #[serde(default)]
    pub period_no: String,
    #[serde(default)]
    pub period_date: String,
    #[serde(default)]
    pub saved_at: String,
    #[serde(default)]
    pub direct: i64,
    #[serde(default)]
    pub indirect: i64,
    #[serde(default)]
    pub tax: i64,
    #[serde(default)]
    pub c: i64,
    #[serde(default)]
    pub d: i64,
    #[serde(default)]
    pub e: i64,
    #[serde(default)]
    pub f: i64,
    #[serde(default)]
    pub g: i64,
    #[serde(default)]
    pub h: i64,
    #[serde(default)]
    pub cum_c: i64,
    #[serde(default)]
    pub progress_pct: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AuditEntry {
    #[serde(default)]
    pub ts: String,
    #[serde(default)]
    pub action: String, // unlock | lock | price_change | import
    #[serde(default)]
    pub detail: String, // numbers / item no only (keeps EN UI CJK-free)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub items: Vec<Item>,
    #[serde(default)]
    pub history: Vec<Snapshot>,
    #[serde(default)]
    pub audit: Vec<AuditEntry>,
}

// ---------------- calculation ----------------

#[derive(Clone, Debug, Serialize)]
pub struct Warning {
    pub code: String,
    pub item_no: String,
    pub zh: String,
    pub en: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct RowResult {
    pub no: String,
    pub contract_amount: i64,
    pub period_qty: String,
    pub cum_qty: String,
    pub prev_amount: i64,
    pub period_amount: i64,
    pub cum_amount: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CalcResult {
    pub rows: Vec<RowResult>,
    pub contract_direct: i64,
    pub contract_indirect_expected: i64,
    pub contract_indirect_imported: Option<i64>,
    pub contract_amount: i64,
    pub direct_period: i64,
    pub indirect_period: i64,
    pub subtotal_period: i64,
    pub tax_period: i64,
    pub c: i64,
    pub d: i64,
    pub e: i64,
    pub f: i64,
    pub g: i64,
    pub h: i64,
    pub retainage_base: i64,
    pub cum_c: i64,
    pub progress_pct: String,
    pub index_change_pct: String,
    pub advance_target_cum: i64,
    /// round(sum of unrounded line amounts) for direct period lines,
    /// and (line-sum total) - (that value): the explicit 1-yuan check.
    pub raw_total_rounded: i64,
    pub rounding_diff: i64,
    pub warnings: Vec<Warning>,
}

fn warn(code: &str, item_no: &str, zh: String, en: String) -> Warning {
    Warning {
        code: code.into(),
        item_no: item_no.into(),
        zh,
        en,
    }
}

pub fn calculate(state: &State) -> Result<CalcResult, String> {
    if state.items.len() > MAX_ITEMS {
        return Err(format!("too many items (max {MAX_ITEMS})"));
    }
    let s = &state.settings;
    let indirect_rate = pct(&s.indirect_rate_pct)?;
    let retainage_rate = pct(&s.retainage_pct)?;
    let tax_rate = pct(&s.tax_pct)?;
    let cum_mode = s.input_mode == "cum";

    let mut warnings = Vec::new();
    let mut rows = Vec::new();
    let mut contract_direct: i128 = 0;
    let mut contract_indirect_imported: i128 = 0;
    let mut has_indirect_items = false;
    let mut direct_period: i128 = 0;
    let mut raw_numer: i128 = 0; // sum of qty4*price2, denom 10^6
    let mut price_decimals_seen: Vec<usize> = Vec::new();

    for it in &state.items {
        let (cq, cq_dec) = qty(&it.contract_qty)?;
        let (up, up_dec) = price(&it.unit_price)?;
        let (pq, _) = qty(&it.prev_qty)?;
        let (iq, _) = qty(&it.input_qty)?;
        if cq_dec > 4 {
            warnings.push(warn(
                "DECIMAL_QTY",
                &it.no,
                format!("項次 {} 契約數量小數 {} 位，超過 4 位，已四捨五入至 4 位計算", it.no, cq_dec),
                format!("Item {} contract quantity has {} decimals (>4); rounded to 4 for calculation", it.no, cq_dec),
            ));
        }
        if up_dec > 2 {
            warnings.push(warn(
                "DECIMAL_PRICE",
                &it.no,
                format!("項次 {} 單價小數 {} 位，超過 2 位，已四捨五入至 2 位計算", it.no, up_dec),
                format!("Item {} unit price has {} decimals (>2); rounded to 2 for calculation", it.no, up_dec),
            ));
        }
        // Integer prices are normal; inconsistency is among prices that
        // do carry decimals (e.g. 1 decimal vs 2 decimals in one BOQ).
        if up != 0 && up_dec > 0 && !price_decimals_seen.contains(&up_dec) {
            price_decimals_seen.push(up_dec);
        }
        let period_q = if cum_mode { iq - pq } else { iq };
        let cum_q = pq + period_q;
        let contract_amount = line_amount(cq, up);
        let prev_amount = line_amount(pq, up);
        let period_amount = line_amount(period_q, up);
        // Cumulative amount is prev + period rounded lines, so periods
        // always add up exactly (never recomputed from cum quantity).
        let cum_amount = prev_amount + period_amount;

        if let Some(imp) = &it.imported_amount {
            if !imp.trim().is_empty() {
                let imp_val = yuan(imp)?;
                if imp_val != contract_amount {
                    warnings.push(warn(
                        "AMOUNT_MISMATCH",
                        &it.no,
                        format!(
                            "項次 {} 匯入複價 {} 元與數量×單價逐項四捨五入 {} 元不一致（差 {} 元）",
                            it.no, imp_val, contract_amount, imp_val - contract_amount
                        ),
                        format!(
                            "Item {} imported amount {} differs from round(qty x price) {} (diff {} yuan)",
                            it.no, imp_val, contract_amount, imp_val - contract_amount
                        ),
                    ));
                }
            }
        }
        if cum_q > cq && cq >= 0 {
            warnings.push(warn(
                "OVER_QTY",
                &it.no,
                format!(
                    "項次 {} 累計數量 {} 超過契約數量 {}（超 {}）",
                    it.no,
                    fmt_scaled(cum_q, 4),
                    fmt_scaled(cq, 4),
                    fmt_scaled(cum_q - cq, 4)
                ),
                format!(
                    "Item {} cumulative qty {} exceeds contract qty {} (over {})",
                    it.no,
                    fmt_scaled(cum_q, 4),
                    fmt_scaled(cq, 4),
                    fmt_scaled(cum_q - cq, 4)
                ),
            ));
        }
        if period_q < 0 {
            warnings.push(warn(
                "NEGATIVE_PERIOD",
                &it.no,
                format!("項次 {} 本期數量為負（{}），請確認是否為減帳/更正", it.no, fmt_scaled(period_q, 4)),
                format!("Item {} period qty is negative ({}); confirm this is a correction", it.no, fmt_scaled(period_q, 4)),
            ));
        }

        if it.category == "indirect" {
            has_indirect_items = true;
            contract_indirect_imported += contract_amount;
        } else {
            contract_direct += contract_amount;
            direct_period += period_amount;
            raw_numer += period_q * up;
        }
        rows.push(RowResult {
            no: it.no.clone(),
            contract_amount: to_i64(contract_amount),
            period_qty: fmt_scaled(period_q, 4),
            cum_qty: fmt_scaled(cum_q, 4),
            prev_amount: to_i64(prev_amount),
            period_amount: to_i64(period_amount),
            cum_amount: to_i64(cum_amount),
        });
    }

    if price_decimals_seen.len() > 1 {
        let list: Vec<String> = price_decimals_seen.iter().map(|d| d.to_string()).collect();
        warnings.push(warn(
            "DECIMAL_MIXED",
            "",
            format!("單價小數位數不一致（出現 {} 位），請確認標單進捨位規範", list.join("/")),
            format!("Inconsistent unit-price decimal places ({} present); check the BOQ rounding rule", list.join("/")),
        ));
    }

    // Indirect cost: rate x direct, both contract and period.
    let contract_indirect_expected = pct_of(contract_direct, indirect_rate);
    if has_indirect_items {
        let diff = contract_indirect_imported - contract_indirect_expected;
        let tol = (contract_direct.abs() / 1000).max(1); // 0.1% or 1 yuan
        if diff.abs() > tol {
            warnings.push(warn(
                "INDIRECT_DEVIATION",
                "",
                format!(
                    "匯入間接工程費 {} 元與直接工程費×{}% = {} 元偏差 {} 元（容許 ±{} 元）",
                    contract_indirect_imported,
                    s.indirect_rate_pct,
                    contract_indirect_expected,
                    diff,
                    tol
                ),
                format!(
                    "Imported indirect cost {} deviates from direct x {}% = {} by {} yuan (tolerance +/-{})",
                    contract_indirect_imported, s.indirect_rate_pct, contract_indirect_expected, diff, tol
                ),
            ));
        }
    }
    let indirect_period = pct_of(direct_period, indirect_rate);
    let subtotal_period = direct_period + indirect_period;
    let tax_period = pct_of(subtotal_period, tax_rate);
    let c = subtotal_period + tax_period;

    let contract_indirect = if has_indirect_items {
        contract_indirect_imported
    } else {
        contract_indirect_expected
    };
    let contract_amount = match &s.contract_amount_override {
        Some(v) if !v.trim().is_empty() => yuan(v)?,
        _ => {
            let sub = contract_direct + contract_indirect;
            sub + pct_of(sub, tax_rate)
        }
    };

    // D: price-index adjustment beyond threshold, on pre-tax subtotal.
    let index_base = parse_scaled(&s.index_base, 4)?.0;
    let index_current = parse_scaled(&s.index_current, 4)?.0;
    let threshold = pct(&s.index_threshold_pct)?;
    let index_change = if index_base != 0 {
        round_div((index_current - index_base) * 1_000_000, index_base)
    } else {
        0
    };
    let d_auto = if index_change.abs() > threshold {
        let excess = index_change - threshold * index_change.signum();
        pct_of(subtotal_period, excess)
    } else {
        0
    };
    let d = match &s.price_adj_override {
        Some(v) if !v.trim().is_empty() => yuan(v)?,
        _ => d_auto,
    };

    let e = yuan(&s.deduction_e)?;
    let retainage_base = c + d - e;
    let f = pct_of(retainage_base, retainage_rate);

    // G: advance recovery, proportional between start% and end%.
    let prev_cum_c = yuan(&s.prev_cum_c)?;
    let cum_c = prev_cum_c + c;
    let progress = if contract_amount != 0 {
        round_div(cum_c * 1_000_000, contract_amount) // percent x10^4
    } else {
        0
    };
    let advance_total = yuan(&s.advance_total)?;
    let advance_prev = yuan(&s.advance_deducted_prev)?;
    let adv_start = pct(&s.advance_start_pct)?;
    let adv_end = pct(&s.advance_end_pct)?;
    // Exact rational target (no intermediate percent rounding, which
    // could shift the recovery by 1 yuan):
    //   target = advance x (cum/contract x100 - start%) / (end% - start%)
    let advance_target = if advance_total <= 0
        || contract_amount <= 0
        || cum_c * 1_000_000 <= adv_start * contract_amount
    {
        0
    } else if adv_end <= adv_start || cum_c * 1_000_000 >= adv_end * contract_amount {
        advance_total
    } else {
        round_div(
            advance_total * (cum_c * 1_000_000 - adv_start * contract_amount),
            contract_amount * (adv_end - adv_start),
        )
    };
    let g = (advance_target - advance_prev).clamp(0, (advance_total - advance_prev).max(0));

    let h = c + d - e - f - g;

    if contract_amount > 0 && cum_c > contract_amount {
        warnings.push(warn(
            "OVER_CONTRACT_AMOUNT",
            "",
            format!("累計估驗計價款 {} 元超過契約金額 {} 元（超 {} 元）", cum_c, contract_amount, cum_c - contract_amount),
            format!("Cumulative valuation {} exceeds contract amount {} (over {} yuan)", cum_c, contract_amount, cum_c - contract_amount),
        ));
    }
    if h < 0 {
        warnings.push(warn(
            "NEGATIVE_PAYABLE",
            "",
            format!("本期應付金額 H 為負（{} 元），請確認扣款/保留款/預付款扣回", h),
            format!("Payable amount H is negative ({} yuan); check deductions/retainage/advance recovery", h),
        ));
    }

    let raw_total_rounded = round_div(raw_numer, 1_000_000);
    Ok(CalcResult {
        rows,
        contract_direct: to_i64(contract_direct),
        contract_indirect_expected: to_i64(contract_indirect_expected),
        contract_indirect_imported: if has_indirect_items {
            Some(to_i64(contract_indirect_imported))
        } else {
            None
        },
        contract_amount: to_i64(contract_amount),
        direct_period: to_i64(direct_period),
        indirect_period: to_i64(indirect_period),
        subtotal_period: to_i64(subtotal_period),
        tax_period: to_i64(tax_period),
        c: to_i64(c),
        d: to_i64(d),
        e: to_i64(e),
        f: to_i64(f),
        g: to_i64(g),
        h: to_i64(h),
        retainage_base: to_i64(retainage_base),
        cum_c: to_i64(cum_c),
        progress_pct: fmt_scaled(progress, 4),
        index_change_pct: fmt_scaled(index_change, 4),
        advance_target_cum: to_i64(advance_target),
        raw_total_rounded: to_i64(raw_total_rounded),
        rounding_diff: to_i64(direct_period - raw_total_rounded),
        warnings,
    })
}

// ---------------- import: CSV / TSV / PCCES XML (tolerant) ----------------

#[derive(Deserialize)]
pub struct ImportReq {
    #[serde(default)]
    pub format: String, // auto | csv | tsv | xml
    pub content: String,
}

#[derive(Serialize)]
pub struct ImportResult {
    pub items: Vec<Item>,
    pub warnings: Vec<Warning>,
}

fn split_delimited(content: &str, delim: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = content.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else if ch == '"' && field.is_empty() {
            in_quotes = true;
        } else if ch == delim {
            row.push(field.trim().to_string());
            field = String::new();
        } else if ch == '\n' || ch == '\r' {
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(field.trim().to_string());
            field = String::new();
            if row.iter().any(|c| !c.is_empty()) {
                rows.push(row);
            }
            row = Vec::new();
        } else {
            field.push(ch);
        }
    }
    row.push(field.trim().to_string());
    if row.iter().any(|c| !c.is_empty()) {
        rows.push(row);
    }
    rows
}

fn header_kind(h: &str) -> Option<&'static str> {
    let t = h.trim().to_lowercase();
    let t = t.replace([' ', '_', '-', '(', ')', '（', '）'], "");
    match t.as_str() {
        "項次" | "編號" | "序號" | "no" | "itemno" | "seq" => Some("no"),
        "pcces編碼" | "編碼" | "代碼" | "code" | "pccescode" | "itemcode" => Some("code"),
        "項目及說明" | "項目" | "名稱" | "工項名稱" | "說明" | "name" | "description" | "item" => {
            Some("name")
        }
        "單位" | "unit" => Some("unit"),
        "數量" | "契約數量" | "qty" | "quantity" => Some("contract_qty"),
        "單價" | "price" | "unitprice" => Some("unit_price"),
        "複價" | "金額" | "總價" | "amount" | "total" => Some("imported_amount"),
        "備註" | "note" | "remark" | "remarks" => Some("note"),
        _ => None,
    }
}

fn is_indirect_name(name: &str) -> bool {
    name.contains("間接工程費") || name.to_lowercase().contains("indirect")
}

pub fn import_delimited(content: &str, delim: char) -> ImportResult {
    let rows = split_delimited(content, delim);
    let mut warnings = Vec::new();
    let mut items = Vec::new();
    if rows.is_empty() {
        return ImportResult { items, warnings };
    }
    // Find a header row within the first 5 rows.
    let mut header_idx: Option<usize> = None;
    let mut colmap: Vec<Option<&'static str>> = Vec::new();
    for (i, r) in rows.iter().take(5).enumerate() {
        let kinds: Vec<Option<&'static str>> = r.iter().map(|c| header_kind(c)).collect();
        if kinds.iter().filter(|k| k.is_some()).count() >= 3 {
            header_idx = Some(i);
            colmap = kinds;
            break;
        }
    }
    let start = match header_idx {
        Some(i) => i + 1,
        None => {
            // PCCES default column order: 項次,項目及說明,單位,數量,單價,複價,備註
            colmap = vec![
                Some("no"),
                Some("name"),
                Some("unit"),
                Some("contract_qty"),
                Some("unit_price"),
                Some("imported_amount"),
                Some("note"),
            ];
            warnings.push(warn(
                "NO_HEADER",
                "",
                "未偵測到標題列，依 PCCES 預設欄序（項次/項目及說明/單位/數量/單價/複價/備註）解析".into(),
                "No header row detected; parsed in PCCES default column order (No/Name/Unit/Qty/Price/Amount/Note)".into(),
            ));
            0
        }
    };
    for r in rows.iter().skip(start) {
        let get = |kind: &str| -> String {
            colmap
                .iter()
                .position(|k| *k == Some(kind))
                .and_then(|i| r.get(i))
                .cloned()
                .unwrap_or_default()
        };
        let name = get("name");
        if name.is_empty() {
            continue;
        }
        // Skip obvious total rows.
        if ["合計", "總計", "小計", "total"].iter().any(|k| name.to_lowercase().contains(k))
            && get("unit_price").is_empty()
        {
            continue;
        }
        let imported = get("imported_amount");
        items.push(Item {
            no: get("no"),
            code: get("code"),
            category: if is_indirect_name(&name) { "indirect".into() } else { "direct".into() },
            name,
            name_en: String::new(),
            unit: get("unit"),
            contract_qty: {
                let v = get("contract_qty");
                if v.is_empty() { "0".into() } else { v }
            },
            unit_price: {
                let v = get("unit_price");
                if v.is_empty() { "0".into() } else { v }
            },
            imported_amount: if imported.is_empty() { None } else { Some(imported) },
            note: get("note"),
            note_en: String::new(),
            prev_qty: "0".into(),
            input_qty: "0".into(),
        });
        if items.len() >= MAX_ITEMS {
            break;
        }
    }
    ImportResult { items, warnings }
}

/// Extract text of the first matching child tag (case-insensitive) or
/// attribute from an XML block. Tolerant, no XML crate.
fn xml_field(block: &str, aliases: &[&str]) -> String {
    let lower = block.to_lowercase();
    for alias in aliases {
        let a = alias.to_lowercase();
        // element form <alias ...>text</alias>
        let open = format!("<{a}");
        if let Some(pos) = lower.find(&open) {
            if let Some(gt) = block[pos..].find('>') {
                let rest = &block[pos + gt + 1..];
                if !block[pos..pos + gt].ends_with('/') {
                    if let Some(end) = rest.to_lowercase().find(&format!("</{a}>")) {
                        let text = rest[..end].trim();
                        // strip any nested tags
                        let mut clean = String::new();
                        let mut in_tag = false;
                        for ch in text.chars() {
                            match ch {
                                '<' => in_tag = true,
                                '>' => in_tag = false,
                                _ if !in_tag => clean.push(ch),
                                _ => {}
                            }
                        }
                        let clean = clean.trim().to_string();
                        if !clean.is_empty() {
                            return clean;
                        }
                    }
                }
            }
        }
        // attribute form alias="value"
        let attr = format!("{a}=\"");
        if let Some(pos) = lower.find(&attr) {
            let rest = &block[pos + attr.len()..];
            if let Some(end) = rest.find('"') {
                let v = rest[..end].trim().to_string();
                if !v.is_empty() {
                    return v;
                }
            }
        }
    }
    String::new()
}

pub fn import_xml(content: &str) -> ImportResult {
    let mut warnings = Vec::new();
    let mut items = Vec::new();
    // Split into candidate item blocks by common container tag names.
    let containers = [
        "payitem", "item", "detail", "row", "boqitem", "工項", "項目", "明細",
    ];
    let lower = content.to_lowercase();
    let mut starts: Vec<usize> = Vec::new();
    for c in containers {
        let needle = format!("<{c}");
        let mut from = 0;
        while let Some(pos) = lower[from..].find(&needle) {
            let abs = from + pos;
            // next char must end the tag name
            let after = lower[abs + needle.len()..].chars().next();
            if matches!(after, Some('>') | Some(' ') | Some('/') | Some('\t')) {
                starts.push(abs);
            }
            from = abs + needle.len();
        }
        if !starts.is_empty() {
            break;
        }
    }
    starts.sort_unstable();
    starts.dedup();
    if starts.is_empty() {
        warnings.push(warn(
            "XML_NO_ITEMS",
            "",
            "XML 中未找到工項節點（Item/PayItem/Detail/工項等），請確認 PCCES XML 格式".into(),
            "No item nodes (Item/PayItem/Detail/...) found in XML; check the PCCES XML format".into(),
        ));
        return ImportResult { items, warnings };
    }
    for (i, &st) in starts.iter().enumerate() {
        let en = starts.get(i + 1).copied().unwrap_or(content.len());
        let block = &content[st..en];
        let name = xml_field(
            block,
            &["name", "description", "itemname", "項目及說明", "項目", "名稱", "說明"],
        );
        if name.is_empty() {
            continue;
        }
        let imported = xml_field(block, &["amount", "total", "複價", "金額"]);
        items.push(Item {
            no: xml_field(block, &["no", "seq", "itemno", "項次", "序號"]),
            code: xml_field(block, &["code", "pccescode", "itemcode", "編碼", "pcces編碼"]),
            category: if is_indirect_name(&name) { "indirect".into() } else { "direct".into() },
            name,
            name_en: String::new(),
            unit: xml_field(block, &["unit", "單位"]),
            contract_qty: {
                let v = xml_field(block, &["qty", "quantity", "數量", "契約數量"]);
                if v.is_empty() { "0".into() } else { v }
            },
            unit_price: {
                let v = xml_field(block, &["unitprice", "price", "單價"]);
                if v.is_empty() { "0".into() } else { v }
            },
            imported_amount: if imported.is_empty() { None } else { Some(imported) },
            note: xml_field(block, &["note", "remark", "備註"]),
            note_en: String::new(),
            prev_qty: "0".into(),
            input_qty: "0".into(),
        });
        if items.len() >= MAX_ITEMS {
            break;
        }
    }
    ImportResult { items, warnings }
}

pub fn import_any(req: &ImportReq) -> ImportResult {
    let content = req.content.trim_start_matches('\u{feff}');
    let fmt = if req.format.is_empty() || req.format == "auto" {
        let head = content.trim_start();
        if head.starts_with('<') {
            "xml"
        } else if content.lines().next().map(|l| l.contains('\t')).unwrap_or(false) {
            "tsv"
        } else {
            "csv"
        }
    } else {
        req.format.as_str()
    };
    match fmt {
        "xml" => import_xml(content),
        "tsv" => import_delimited(content, '\t'),
        _ => import_delimited(content, ','),
    }
}

// ---------------- built-in example ----------------

fn ex_item(
    no: &str,
    code: &str,
    name: &str,
    name_en: &str,
    unit: &str,
    cq: &str,
    up: &str,
    imported: &str,
    prev: &str,
    input: &str,
    category: &str,
    note: &str,
    note_en: &str,
) -> Item {
    Item {
        no: no.into(),
        code: code.into(),
        name: name.into(),
        name_en: name_en.into(),
        unit: unit.into(),
        contract_qty: cq.into(),
        unit_price: up.into(),
        imported_amount: Some(imported.into()),
        note: note.into(),
        note_en: note_en.into(),
        category: category.into(),
        prev_qty: prev.into(),
        input_qty: input.into(),
    }
}

/// Synthetic example built from public BOQ structure （示範，非正式資料）.
/// Includes the "one extra dollar" case: three test-fee lines of
/// 3 x 333.50 = 1,000.5 each round up to 1,001 (line sum 3,003), while
/// rounding the raw total 3,001.5 gives 3,002 — a 1-yuan difference the
/// platform surfaces explicitly instead of hiding.
pub fn example_state() -> State {
    let items = vec![
        ex_item("1", "0101000001", "假設工程及工地設施", "Temporary works and site facilities", "式", "1", "680000", "680000", "0.6", "0.2", "direct", "", ""),
        ex_item("2", "0231100002", "土方開挖", "Earth excavation", "m3", "1250.5", "285.50", "357018", "600", "350.25", "direct", "", ""),
        ex_item("3", "0231500003", "土方回填夯實", "Backfill and compaction", "m3", "980", "165.75", "162435", "400", "300", "direct", "", ""),
        ex_item("4", "0321000004", "鋼筋 SD420", "Reinforcing steel SD420", "t", "86.4", "28500", "2462400", "30", "18.5", "direct", "", ""),
        ex_item("5", "0331000005", "混凝土 280 kgf/cm2", "Concrete 280 kgf/cm2", "m3", "420.75", "3650", "1535738", "150", "95.5", "direct", "", ""),
        ex_item("6", "0261000006", "HDPE 管 D600", "HDPE pipe D600", "m", "860", "4200", "3612000", "300", "180", "direct", "", ""),
        ex_item("7", "0263000007", "人孔鑄鐵蓋", "Manhole cast-iron cover", "座", "24", "18500", "444000", "8", "6", "direct", "", ""),
        ex_item("8", "0274200008", "瀝青混凝土鋪面", "Asphalt concrete pavement", "m2", "3200", "520", "1664000", "0", "850", "direct", "", ""),
        ex_item("9", "0145000009", "鋼筋試驗費（多一元示範）", "Rebar test fee (one-dollar demo)", "次", "3", "333.50", "1001", "0", "3", "direct", "3×333.50=1000.5→1001", "3 x 333.50 = 1000.5 -> 1001"),
        ex_item("10", "0145000010", "混凝土試驗費（多一元示範）", "Concrete test fee (one-dollar demo)", "次", "3", "333.50", "1001", "0", "3", "direct", "3×333.50=1000.5→1001", "3 x 333.50 = 1000.5 -> 1001"),
        ex_item("11", "0145000011", "瀝青試驗費（多一元示範）", "Asphalt test fee (one-dollar demo)", "次", "3", "333.50", "1001", "0", "3", "direct", "3×333.50=1000.5→1001", "3 x 333.50 = 1000.5 -> 1001"),
        ex_item("12", "0999000012", "間接工程費", "Indirect cost", "式", "1", "873648", "873648", "0", "0", "indirect", "直接工程費×8%", "8% of direct cost"),
    ];
    State {
        settings: Settings {
            project: "示範工程：市區排水改善工程（示範非正式資料）".into(),
            project_en: "Demo project: urban drainage improvement (demo, not official data)".into(),
            period_no: "6".into(),
            period_date: "2026-12-25".into(),
            input_mode: "period".into(),
            indirect_rate_pct: "8".into(),
            retainage_pct: "5".into(),
            tax_pct: "5".into(),
            advance_total: "1238395".into(),
            advance_deducted_prev: "240404".into(),
            advance_start_pct: "20".into(),
            advance_end_pct: "80".into(),
            index_base: "100".into(),
            index_current: "103.8".into(),
            index_threshold_pct: "2.5".into(),
            deduction_e: "15000".into(),
            price_adj_override: None,
            contract_amount_override: None,
            prev_cum_c: "3919217".into(),
            locked: true,
        },
        items,
        history: vec![],
        audit: vec![],
    }
}

// ---------------- CSV export (valuation sheet) ----------------

fn csv_escape(v: &str) -> String {
    tw_data_utils::csv_escape(v)
}

pub fn export_csv(state: &State) -> Result<String, String> {
    let r = calculate(state)?;
    let s = &state.settings;
    let mut out = String::new();
    out.push_str(&format!("估驗請款計價單 Valuation sheet,{}\n", csv_escape(&s.project)));
    out.push_str(&format!("期別 Period,{},日期 Date,{}\n", s.period_no, s.period_date));
    out.push_str("進捨位規則 Rounding,逐項複價四捨五入至元;總額為逐項加總 (per-line round half-up to yuan; totals are sums of rounded lines)\n");
    out.push_str("項次 No,PCCES編碼 Code,項目及說明 Item,單位 Unit,契約數量 Contract qty,單價 Unit price,契約複價 Contract amount,前期累計數量 Prev cum qty,本期數量 Period qty,累計數量 Cum qty,本期金額 Period amount,累計金額 Cum amount,備註 Note\n");
    for (it, row) in state.items.iter().zip(r.rows.iter()) {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            csv_escape(&it.no),
            csv_escape(&it.code),
            csv_escape(&it.name),
            csv_escape(&it.unit),
            it.contract_qty,
            it.unit_price,
            row.contract_amount,
            it.prev_qty,
            row.period_qty,
            row.cum_qty,
            row.period_amount,
            row.cum_amount,
            csv_escape(&it.note)
        ));
    }
    out.push_str(&format!("直接工程費(本期) Direct (period),{}\n", r.direct_period));
    out.push_str(&format!("間接工程費(本期) Indirect (period),{}\n", r.indirect_period));
    out.push_str(&format!("營業稅 VAT, {}\n", r.tax_period));
    out.push_str(&format!("C 估驗計價款 Valuation amount C,{}\n", r.c));
    out.push_str(&format!("D 物價指數調整 Price adjustment D,{}\n", r.d));
    out.push_str(&format!("E 扣款 Deductions E,{}\n", r.e));
    out.push_str(&format!("F 保留款 Retainage F (on C+D-E={}),{}\n", r.retainage_base, r.f));
    out.push_str(&format!("G 扣回預付款 Advance recovery G,{}\n", r.g));
    out.push_str(&format!("H 應付金額 Payable H = C+D-E-F-G,{}\n", r.h));
    out.push_str(&format!("累計估驗計價款 Cumulative C,{}\n", r.cum_c));
    out.push_str(&format!("契約金額 Contract amount,{}\n", r.contract_amount));
    out.push_str(&format!("完成百分比 Progress %,{}%\n", r.progress_pct));
    Ok(out)
}

// ---------------- HTTP API ----------------

async fn health() -> impl IntoResponse {
    Json(json!({"status": "ok", "service": "taiwan-valuation-payment", "version": env!("CARGO_PKG_VERSION")}))
}

async fn api_example() -> impl IntoResponse {
    Json(example_state())
}

async fn api_calc(Json(state): Json<State>) -> impl IntoResponse {
    match calculate(&state) {
        Ok(r) => (StatusCode::OK, Json(json!(r))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({"error": e}))).into_response(),
    }
}

async fn api_import(Json(req): Json<ImportReq>) -> impl IntoResponse {
    if req.content.len() > MAX_BODY {
        return (StatusCode::PAYLOAD_TOO_LARGE, Json(json!({"error": "too large"}))).into_response();
    }
    let r = import_any(&req);
    (StatusCode::OK, Json(json!(r))).into_response()
}

async fn api_export(Json(state): Json<State>) -> impl IntoResponse {
    match export_csv(&state) {
        Ok(csv) => (
            StatusCode::OK,
            [("content-type", "text/csv; charset=utf-8")],
            csv,
        )
            .into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({"error": e}))).into_response(),
    }
}

fn state_path() -> std::path::PathBuf {
    let dir = std::env::var("DATA_DIR").unwrap_or_else(|_| "data".into());
    std::path::Path::new(&dir).join("state.json")
}

async fn api_get_state() -> impl IntoResponse {
    match std::fs::read_to_string(state_path()) {
        Ok(text) => match serde_json::from_str::<State>(&text) {
            Ok(st) => (StatusCode::OK, Json(json!(st))).into_response(),
            Err(_) => (StatusCode::OK, Json(json!(null))).into_response(),
        },
        Err(_) => (StatusCode::OK, Json(json!(null))).into_response(),
    }
}

async fn api_put_state(Json(state): Json<State>) -> impl IntoResponse {
    if state.items.len() > MAX_ITEMS {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "too many items"}))).into_response();
    }
    // Validate numbers before persisting.
    if let Err(e) = calculate(&state) {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": e}))).into_response();
    }
    let path = state_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    match serde_json::to_string(&state) {
        Ok(text) => {
            if std::fs::write(&tmp, &text).is_ok() && std::fs::rename(&tmp, &path).is_ok() {
                (StatusCode::OK, Json(json!({"status": "saved", "bytes": text.len()}))).into_response()
            } else {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": "write failed"}))).into_response()
            }
        }
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({"error": e.to_string()}))).into_response(),
    }
}



// ---- Batch C flagship parity: local AI gate + evidence labelling ----
// Start/stop toggles only this service's AI gate (shared Ollama untouched).
// Load/temperature: >=90C defers, >=85C downshifts (see ai_status.rs);
// unreadable load/temperature is cannot_judge, never "idle/safe".
mod ai_status;
static AI_GATE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);
async fn ai_status_h() -> axum::Json<serde_json::Value> {
    axum::Json(ai_status::status_json(
        AI_GATE.load(std::sync::atomic::Ordering::Relaxed)))
}
async fn ai_start_h() -> axum::Json<serde_json::Value> {
    AI_GATE.store(true, std::sync::atomic::Ordering::Relaxed);
    ai_status_h().await
}
async fn ai_stop_h() -> axum::Json<serde_json::Value> {
    AI_GATE.store(false, std::sync::atomic::Ordering::Relaxed);
    ai_status_h().await
}
async fn evidence_h() -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({
        "schema": "tw-evidence-label/1",
        "evidence_classes": ["observed","satellite","model","registry",
                             "statistics","cannot_judge"],
        "pmtiles": "cannot_judge",
        "pmtiles_note_zh": "本套非 GIS 圖磚服務，PMTiles 不適用，明示 cannot_judge，不假造",
        "pmtiles_note_en": "Not a GIS tile service; PMTiles not applicable, declared cannot_judge, never fabricated",
        "cannot_judge_note": "cannot_judge 不代表安全/良好；缺資料不臆測",
        "creator": "HHHuang", "license": "MIT"
    }))
}

#[tokio::main]
async fn main() {
    let app = Router::new().route("/api/ai/status", axum::routing::get(ai_status_h)).route("/api/ai/start", axum::routing::post(ai_start_h)).route("/api/ai/stop", axum::routing::post(ai_stop_h)).route("/api/evidence", axum::routing::get(evidence_h))
        .route("/", get(|| async { Html(INDEX) }))
        .route("/api/health", get(health))
        .route("/api/example", get(api_example))
        .route("/api/calc", post(api_calc))
        .route("/api/import", post(api_import))
        .route("/api/export", post(api_export))
        .route("/api/state", get(api_get_state).put(api_put_state))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        ;
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8913);
    let addr = service_core::resolve_bind(std::env::var("BIND_ADDR").ok().as_deref(), None, port);
    println!("taiwan-valuation-payment listening on http://{addr}");
    let listener = match service_core::runtime::make_listener(&addr).await {
        Ok(v) => v,
        Err(e) => { eprintln!("error: cannot bind {addr}: {e} (address already in use or invalid; set PORT or BIND_ADDR to a free address)"); std::process::exit(1); }
    };
    let activity = std::sync::Arc::new(service_core::Activity::new());
    let idle_secs = service_core::idle_secs_from_env();
    let app = service_core::runtime::with_activity_tracking(app, activity.clone());
    if let Err(e) = axum::serve(listener, app)
        .with_graceful_shutdown(service_core::runtime::shutdown_signal(activity, idle_secs))
        .await { eprintln!("error: server failed: {e }"); std::process::exit(1); }
}

// ---------------- tests ----------------

#[cfg(test)]
mod tests {
    use super::*;

    fn item(no: &str, cq: &str, up: &str, prev: &str, input: &str) -> Item {
        Item {
            no: no.into(),
            code: String::new(),
            name: no.into(),
            name_en: no.into(),
            unit: "式".into(),
            contract_qty: cq.into(),
            unit_price: up.into(),
            imported_amount: None,
            note: String::new(),
            note_en: String::new(),
            category: "direct".into(),
            prev_qty: prev.into(),
            input_qty: input.into(),
        }
    }
    fn state(items: Vec<Item>) -> State {
        State {
            settings: Settings {
                indirect_rate_pct: "0".into(),
                retainage_pct: "0".into(),
                tax_pct: "0".into(),
                ..Settings::default()
            },
            items,
            history: vec![],
            audit: vec![],
        }
    }

    #[test]
    fn exact_fixed_point_parsing() {
        assert_eq!(qty("1250.5").unwrap(), (12_505_000, 1));
        assert_eq!(price("285.50").unwrap(), (28_550, 2));
        assert_eq!(qty("1,234.5678").unwrap().0, 12_345_678);
        assert_eq!(price("１２３.４５").unwrap().0, 12_345);
        assert_eq!(yuan("(1,000)").unwrap(), -1000);
        // extra decimals rounded half-up, decimals reported for warning
        assert_eq!(qty("1.23456").unwrap(), (12_346, 5));
        assert_eq!(price("10.005").unwrap(), (1001, 3));
        assert!(qty("abc").is_err());
    }

    #[test]
    fn line_rounding_half_up() {
        // 3 x 333.50 = 1000.5 -> 1001; 2.5 x 401 = 1002.5 -> 1003
        assert_eq!(line_amount(30_000, 33_350), 1001);
        assert_eq!(line_amount(25_000, 40_100), 1003);
        // just below half stays down: 1 x 1000.49 -> 1000
        assert_eq!(line_amount(10_000, 100_049), 1000);
        // negative correction rounds half away from zero
        assert_eq!(line_amount(-30_000, 33_350), -1001);
    }

    #[test]
    fn one_extra_dollar_case() {
        // Three lines of 1000.5: per-line rounding sums to 3003, while
        // rounding the raw total 3001.5 gives 3002. Platform must use
        // the per-line sum (3003) and expose diff = +1 explicitly.
        let st = state(vec![
            item("9", "3", "333.50", "0", "3"),
            item("10", "3", "333.50", "0", "3"),
            item("11", "3", "333.50", "0", "3"),
        ]);
        let r = calculate(&st).unwrap();
        assert_eq!(r.direct_period, 3003);
        assert_eq!(r.raw_total_rounded, 3002);
        assert_eq!(r.rounding_diff, 1);
        assert_eq!(r.rows.iter().map(|x| x.period_amount).sum::<i64>(), r.direct_period);
    }

    #[test]
    fn amount_mismatch_detected() {
        // Imported BOQ amount used total-rounding (3002 for 3 lines is
        // fine per line, but a single line imported as 1000 is wrong).
        let mut it = item("9", "3", "333.50", "0", "3");
        it.imported_amount = Some("1000".into());
        let r = calculate(&state(vec![it])).unwrap();
        assert!(r.warnings.iter().any(|w| w.code == "AMOUNT_MISMATCH"));
        // Correct imported amount: no warning.
        let mut it2 = item("9", "3", "333.50", "0", "3");
        it2.imported_amount = Some("1001".into());
        let r2 = calculate(&state(vec![it2])).unwrap();
        assert!(!r2.warnings.iter().any(|w| w.code == "AMOUNT_MISMATCH"));
    }

    #[test]
    fn indirect_rate_and_deviation() {
        let mut st = state(vec![item("1", "1", "1000000", "0", "0.5")]);
        st.settings.indirect_rate_pct = "8".into();
        let r = calculate(&st).unwrap();
        assert_eq!(r.direct_period, 500_000);
        assert_eq!(r.indirect_period, 40_000);
        assert_eq!(r.contract_indirect_expected, 80_000);
        // Imported indirect item deviating beyond tolerance warns.
        let mut ind = item("2", "1", "100000", "0", "0");
        ind.category = "indirect".into();
        ind.name = "間接工程費".into();
        st.items.push(ind);
        let r2 = calculate(&st).unwrap();
        assert_eq!(r2.contract_indirect_imported, Some(100_000));
        assert!(r2.warnings.iter().any(|w| w.code == "INDIRECT_DEVIATION"));
        // Matching imported indirect: no warning, contract uses imported.
        st.items[1].unit_price = "80000".into();
        let r3 = calculate(&st).unwrap();
        assert!(!r3.warnings.iter().any(|w| w.code == "INDIRECT_DEVIATION"));
    }

    #[test]
    fn retainage_on_c_plus_d_minus_e() {
        let mut st = state(vec![item("1", "1", "1000000", "0", "1")]);
        st.settings.retainage_pct = "5".into();
        st.settings.deduction_e = "20000".into();
        st.settings.price_adj_override = Some("30000".into());
        let r = calculate(&st).unwrap();
        assert_eq!(r.c, 1_000_000);
        assert_eq!(r.retainage_base, 1_010_000);
        assert_eq!(r.f, 50_500);
        assert_eq!(r.h, 1_000_000 + 30_000 - 20_000 - 50_500);
    }

    #[test]
    fn advance_recovery_20_to_80() {
        // Contract 10,000,000; advance 1,000,000.
        let mk = |prev_cum: &str, period_amt: &str, deducted: &str| {
            let mut st = state(vec![item("1", "1", period_amt, "0", "1")]);
            st.settings.contract_amount_override = Some("10000000".into());
            st.settings.advance_total = "1000000".into();
            st.settings.advance_deducted_prev = deducted.into();
            st.settings.prev_cum_c = prev_cum.into();
            calculate(&st).unwrap()
        };
        // progress 10% -> no recovery yet
        assert_eq!(mk("0", "1000000", "0").g, 0);
        // progress 50% -> target (50-20)/60 x 1,000,000 = 500,000
        let r = mk("4000000", "1000000", "333333");
        assert_eq!(r.advance_target_cum, 500_000);
        assert_eq!(r.g, 166_667);
        // progress >= 80% -> fully recovered
        let r2 = mk("7000000", "1000000", "833333");
        assert_eq!(r2.advance_target_cum, 1_000_000);
        assert_eq!(r2.g, 166_667);
        // never negative, never over-recover
        assert_eq!(mk("9000000", "1000000", "1000000").g, 0);
    }

    #[test]
    fn price_index_threshold() {
        let mk = |current: &str| {
            let mut st = state(vec![item("1", "1", "1000000", "0", "1")]);
            st.settings.index_base = "100".into();
            st.settings.index_current = current.into();
            st.settings.index_threshold_pct = "2.5".into();
            calculate(&st).unwrap()
        };
        assert_eq!(mk("102.5").d, 0); // exactly at threshold
        assert_eq!(mk("103.8").d, 13_000); // excess 1.3% of 1,000,000
        assert_eq!(mk("96.2").d, -13_000); // downward adjustment
        assert_eq!(mk("103.8").index_change_pct, "3.8");
    }

    #[test]
    fn tax_and_full_formula_example() {
        let r = calculate(&example_state()).unwrap();
        assert_eq!(r.contract_direct, 10_920_594);
        assert_eq!(r.contract_indirect_expected, 873_648);
        assert_eq!(r.contract_amount, 12_383_954);
        assert_eq!(r.direct_period, 2_473_549);
        assert_eq!(r.indirect_period, 197_884);
        assert_eq!(r.subtotal_period, 2_671_433);
        assert_eq!(r.tax_period, 133_572);
        assert_eq!(r.c, 2_805_005);
        assert_eq!(r.d, 34_729);
        assert_eq!(r.e, 15_000);
        assert_eq!(r.f, 141_237);
        assert_eq!(r.g, 467_501);
        assert_eq!(r.h, 2_215_996);
        assert_eq!(r.h, r.c + r.d - r.e - r.f - r.g);
        assert_eq!(r.cum_c, 6_724_222);
        // example is clean: no mismatch / over-qty / deviation warnings
        assert!(
            r.warnings.is_empty(),
            "example warnings: {:?}",
            r.warnings.iter().map(|w| &w.code).collect::<Vec<_>>()
        );
        // the three demo lines are inside the period total at 1001 each
        let demo: i64 = r.rows[8..11].iter().map(|x| x.period_amount).sum();
        assert_eq!(demo, 3003);
    }

    #[test]
    fn over_qty_and_over_contract_warnings() {
        let mut st = state(vec![item("1", "10", "1000", "8", "5")]);
        let r = calculate(&st).unwrap();
        assert!(r.warnings.iter().any(|w| w.code == "OVER_QTY"));
        st.settings.contract_amount_override = Some("1000".into());
        st.settings.prev_cum_c = "900".into();
        let r2 = calculate(&st).unwrap();
        assert!(r2.warnings.iter().any(|w| w.code == "OVER_CONTRACT_AMOUNT"));
    }

    #[test]
    fn cum_input_mode_converts() {
        let mut st = state(vec![item("1", "100", "1000", "30", "55")]);
        st.settings.input_mode = "cum".into();
        let r = calculate(&st).unwrap();
        assert_eq!(r.rows[0].period_qty, "25");
        assert_eq!(r.rows[0].cum_qty, "55");
        assert_eq!(r.rows[0].period_amount, 25_000);
        assert_eq!(r.rows[0].cum_amount, 55_000);
    }

    #[test]
    fn decimal_warnings() {
        let st = state(vec![
            item("1", "1.23456", "100.005", "0", "1"),
            item("2", "1", "100.5", "0", "1"),
            item("3", "1", "100", "0", "1"),
        ]);
        let r = calculate(&st).unwrap();
        assert!(r.warnings.iter().any(|w| w.code == "DECIMAL_QTY"));
        assert!(r.warnings.iter().any(|w| w.code == "DECIMAL_PRICE"));
        assert!(r.warnings.iter().any(|w| w.code == "DECIMAL_MIXED"));
    }

    #[test]
    fn import_csv_tsv_xml() {
        let csv = "項次,項目及說明,單位,數量,單價,複價,備註,PCCES編碼\n1,土方開挖,m3,\"1,250.5\",285.50,357018,,0231100002\n2,間接工程費,式,1,873648,873648,,\n";
        let r = import_any(&ImportReq { format: "auto".into(), content: csv.into() });
        assert_eq!(r.items.len(), 2);
        assert_eq!(r.items[0].contract_qty, "1,250.5");
        assert_eq!(r.items[0].code, "0231100002");
        assert_eq!(r.items[1].category, "indirect");

        let tsv = "項次\t項目及說明\t單位\t數量\t單價\t複價\n1\t鋼筋\tt\t86.4\t28500\t2462400\n";
        let r2 = import_any(&ImportReq { format: "auto".into(), content: tsv.into() });
        assert_eq!(r2.items.len(), 1);
        assert_eq!(r2.items[0].unit_price, "28500");

        let xml = r#"<?xml version="1.0"?><BOQ><PayItem><No>1</No><Code>0231100002</Code><Name>土方開挖</Name><Unit>m3</Unit><Quantity>1250.5</Quantity><UnitPrice>285.50</UnitPrice><Amount>357018</Amount></PayItem><PayItem no="2" name="間接工程費" unit="式" qty="1" price="873648" amount="873648"/></BOQ>"#;
        let r3 = import_any(&ImportReq { format: "auto".into(), content: xml.into() });
        assert_eq!(r3.items.len(), 2);
        assert_eq!(r3.items[0].name, "土方開挖");
        assert_eq!(r3.items[0].contract_qty, "1250.5");
        assert_eq!(r3.items[1].category, "indirect");

        // Chinese-tag XML
        let xml2 = "<標單><工項><項次>1</項次><項目及說明>混凝土</項目及說明><單位>m3</單位><數量>420.75</數量><單價>3650</單價><複價>1535738</複價></工項></標單>";
        let r4 = import_any(&ImportReq { format: "xml".into(), content: xml2.into() });
        assert_eq!(r4.items.len(), 1);
        assert_eq!(r4.items[0].unit_price, "3650");
    }

    #[test]
    fn export_csv_contains_formula() {
        let csv = export_csv(&example_state()).unwrap();
        assert!(csv.contains("2215996"));
        assert!(csv.contains("H = C+D-E-F-G"));
    }
}
