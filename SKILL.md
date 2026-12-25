---
name: taiwan-valuation-payment
description: "Progress-payment (valuation) calculation for Taiwan public works: PCCES BOQ import, exact integer-yuan arithmetic, retainage/advance recovery/price adjustment (H=C+D-E-F-G), CSV export and state persistence. 使用者要做公共工程估驗請款計算、匯入PCCES/CSV標單、算保留款/預付款扣回/物價指數調整，或匯出估驗單CSV時。Use for Taiwan public-works progress payment valuation, BOQ import, retainage/advance/price-adjustment math."
---

# 台灣公共工程線上估驗請款平台（taiwan-valuation-payment）

**Taiwan Public-Works Online Valuation & Payment Platform** · Creator: HHHuang · License: MIT · Repo: https://github.com/thorughbred78ai-svg/taiwan-valuation-payment

## 用途與觸發時機 / Purpose & when to use

整數元精確運算（逐項複價四捨五入至元、總額=逐項加總、差1元明確顯示）：標單匯入、單價鎖定與稽核紀錄、間接費/營業稅、H=C+D-E-F-G、物調門檻、檢核警告、歷史期別。Exact integer-yuan valuation; results require supervisor/agency approval.

觸發：使用者要做公共工程估驗請款計算、匯入PCCES/CSV標單、算保留款/預付款扣回/物價指數調整，或匯出估驗單CSV時。Use for Taiwan public-works progress payment valuation, BOQ import, retainage/advance/price-adjustment math.

## 安裝與啟動 / Install & run

```bash
git clone https://github.com/thorughbred78ai-svg/taiwan-valuation-payment.git
cd taiwan-valuation-payment
cargo run --release   # http://127.0.0.1:8913
# 或下載 GitHub Releases 的 Linux x86_64 binary 直接執行（若該 repo 有 release）
curl http://127.0.0.1:8913/api/health   # 先確認服務已啟動
```

環境變數 / Environment: `PORT`（預設8913）、`DATA_DIR`（預設`data`，state存`$DATA_DIR/state.json`）、`IDLE_TIMEOUT_SECS`（預設600，0停用）。離線可用、免金鑰。

服務僅綁 `127.0.0.1:8913`、無登入。Agent 呼叫前先打健康檢查；連不上時先啟動服務（或確認 socket activation），不要假造結果。The service binds localhost only; health-check before calling and never fabricate results if it is down.

## API 端點 / API endpoints

完整說明見 [docs/API.md](docs/API.md)；MCP 包裝方式見 [mcp/README.md](mcp/README.md)（本 repo 未內建 MCP server，以 HTTP 呼叫為準）。

| 方法 Method | 路徑 Path | 說明 Description | 輸入 Input | 輸出 Output |
|---|---|---|---|---|
| GET | `/` | 網頁介面 Web UI | - | HTML |
| GET | `/api/health` | 健康檢查 | - | JSON status/service/version |
| GET | `/api/example` | 內建範例state（示範資料） | - | JSON State |
| POST | `/api/calc` | 估驗計算 | 完整State JSON（見輸入輸出） | JSON逐項rows與contract/direct/indirect/tax/c/d/e/f/g/h、cum_c、progress_pct、rounding_diff、warnings |
| POST | `/api/import` | 標單匯入 | `{"format":"auto\|csv\|tsv\|xml","content":"..."}` | JSON items+警告；content過大回413 |
| POST | `/api/export` | 估驗單CSV匯出 | 完整State JSON | text/csv |
| GET | `/api/state` | 讀後端持久化state | - | JSON State；無檔或損壞回null |
| PUT | `/api/state` | 寫後端持久化state（覆寫state.json） | 完整State JSON | JSON {status:saved,bytes}；驗證失敗400 |

## curl 範例 / Examples

```bash
curl http://127.0.0.1:8913/api/health
curl http://127.0.0.1:8913/api/example > /tmp/state.json && curl -X POST http://127.0.0.1:8913/api/calc -H 'content-type: application/json' -d @/tmp/state.json
curl -X POST http://127.0.0.1:8913/api/import -H 'content-type: application/json' -d '{"format":"csv","content":"項次,項目及說明,單位,數量,單價\n1,排水管,M,100,1200\n"}'
```

## 輸入輸出 / Input & output notes

State=`{settings,items[],history[],audit[]}`；金額/數量/百分比皆字串（定點：數量4位、單價2位、百分比4位）。item欄位：no/code/name/name_en/unit/contract_qty/unit_price/imported_amount/note/category(direct|indirect)/prev_qty/input_qty。settings含period_no/input_mode(period|cum)/indirect_rate_pct/retainage_pct/tax_pct/advance_*/index_*/deduction_e/price_adj_override/contract_amount_override/prev_cum_c/locked。先GET /api/example取得完整範本再改。

## 限制 / Limitations

- 非官方工具；估驗結果應經監造與機關核定，不得作請款/扣款/歸責唯一依據。
- PCCES XML為寬容解析非官方schema驗證；物調為單一指數簡化模型；進捨位預設四捨五入至元，契約另有規範須自行核對。
- 範例為示範資料非機關正式資料。

## 安全 / Safety

僅綁127.0.0.1、無登入。`PUT /api/state`會覆寫本機state.json，Agent執行前須先GET備份並取得使用者確認；標單可能含工程敏感資訊，勿外傳或寫入公開repo。

- 不要把任何金鑰/token 寫入本檔、README、程式碼或 commit；需要金鑰時用環境變數或單次請求帶入，範例一律佔位符。Never commit keys/tokens; use environment variables or per-request fields with placeholders in docs.
- 本工具為輔助參考，AI 產出須經使用者專業判斷，不得作為行政處分/正式判定之唯一依據。AI output requires professional human judgment and must not be the sole basis for official decisions.

## 雙語摘要 / Bilingual summary

- 繁體中文：台灣公共工程線上估驗請款平台，本機 Rust axum 服務（`http://127.0.0.1:8913`），端點與限制如上表；先健康檢查、再呼叫、結果附限制說明。
- English: Taiwan Public-Works Online Valuation & Payment Platform, a local Rust axum service at `http://127.0.0.1:8913`. Health-check first, call the endpoints above, and report results together with the stated limitations.
