# Taiwan Valuation & Payment — Exact-yuan progress payments

> **Pain point:** Spreadsheet valuation errors cost contractors and agencies. This does PCCES BOQ import with exact integer-yuan arithmetic, retainage and price adjustment.

[English](#english) | [繁體中文](#zh-tw)

**One-line install:** `git clone https://github.com/thorughbred78ai-svg/taiwan-valuation-payment && cd taiwan-valuation-payment && cargo run --release → http://127.0.0.1:8913`

![screenshot](docs/screenshot.png)

**Ecosystem:** [Taiwan GIS AI](https://github.com/thorughbred78ai-svg/taiwan-gis-ai) · [Gov Data MCP](https://github.com/thorughbred78ai-svg/taiwan-gov-data-mcp) · [Showcase](https://thorughbred78ai-svg.github.io/)

---

<a id="zh-tw"></a>

# 台灣公共工程線上估驗請款平台（taiwan-valuation-payment）

[繁體中文](#繁體中文) | [English](#english)

## 繁體中文

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE) [![Release](https://img.shields.io/github/v/release/thorughbred78ai-svg/taiwan-valuation-payment)](https://github.com/thorughbred78ai-svg/taiwan-valuation-payment/releases) [![Rust](https://img.shields.io/badge/Rust-axum-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)

![主畫面截圖 Screenshot](docs/screenshot.png)

**一行啟動 / Quick start：** `git clone https://github.com/thorughbred78ai-svg/taiwan-valuation-payment.git && cd taiwan-valuation-payment && cargo run --release`，然後開啟 <http://127.0.0.1:8913>。預編譯 binary（Linux x86_64）見 [Releases](https://github.com/thorughbred78ai-svg/taiwan-valuation-payment/releases)。

創作者：HHHuang。授權：MIT（見 LICENSE）。**非官方工具，與任何機關無隸屬關係；估驗結果應經監造與機關核定後據以辦理，不得作為請款、扣款或歸責認定之唯一依據。**

Rust axum 單一服務（綁 `127.0.0.1:8913`，前端內嵌 binary、無外部函式庫/CDN、離線可用、免金鑰）：

- **金額精確（防多一元）**：金額一律整數「元」以 i128 運算，金額路徑完全不用浮點數；數量定點 4 位、單價定點 2 位、百分比定點 4 位（整數縮放）。**逐項複價四捨五入至元，總額＝逐項加總**，不以總量重算；「未進捨位總額四捨五入」與逐項加總的差額明確顯示，差 1 元不隱藏。累計金額＝前期＋本期逐期加總，不以累計數量重算
- **標單匯入**：CSV / TSV 貼上（可直接從 Excel 複製貼上）/ 檔案匯入 / PCCES XML（寬容解析常見標籤與屬性，中英文標籤皆可）；Excel 請另存 CSV（UTF-8）。PCCES 欄位：項次、項目及說明、單位、數量、單價、複價、備註、PCCES 編碼；無標題列時依 PCCES 預設欄序解析並警告
- **單價鎖定**：匯入後契約工項單價自動鎖定；解鎖、重新鎖定與每次單價變更（舊值→新值）皆寫入紀錄
- **每期完成數量**：本期數量 / 累計數量二選一，切換時自動換算
- **間接工程費**：依直接工程費比例自動計算（比例可設定）；匯入標單含間接工程費項時與比例計算對照檢核，偏差超過 0.1%（或 1 元）警告；間接項不重複計入
- **估驗公式**（鐵道局估驗請款計價單格式）：應付 **H = C + D − E − F − G**；C 估驗計價款（直接＋間接＋營業稅 5%）、D 物價指數調整、E 扣款、F 保留款（以 **C+D−E** 為基礎，比例可設定）、G 扣回預付款（完成達 20% 起至 80% 依比例扣回，起訖百分比可設定，累計應扣回扣除已扣回為本期 G，不超扣、不為負）
- **物價指數調整**：指數漲跌幅超過門檻（預設 2.5%，可設定）的超出部分，乘以本期未稅小計；下跌同理扣減；可手動覆寫 D
- **檢核警告**：累計數量超契約量、匯入複價與數量×單價逐項四捨五入不一致、間接費比例偏差、數量小數超過 4 位 / 單價超過 2 位、單價小數位數不一致、累計請款超契約金額、本期數量為負、應付金額為負
- **估驗單產製**：瀏覽器列印 / PDF（列印版面含逐項明細與 C/D/E/F/G/H）、CSV 匯出
- **歷史期別**：本期快照保存（localStorage + 後端 JSON `data/state.json` 持久化，`/api/state`），任兩期比較差異
- **雙語介面**：繁體中文 / English 即時切換（字典式 i18n、localStorage），含警告訊息與列印估驗單
- **部署**：systemd user socket activation（`systemd/`）+ 閒置 600 秒自動退出（`IDLE_TIMEOUT_SECS=0` 停用）；mimalloc 為 default feature（`--no-default-features` 還原系統 allocator）

## 查詢結論（設計依據）

國外參考僅借鑑設計、不複製程式碼：constructelligence-lab/construction-mcp（MIT，pay app 錯誤檢查概念）、os-construction/construction-calcs（MIT，retainage / AIA G702 公式概念）、KaiserIIII/construction-cost-analyzer（BOQ 結構概念）。台灣部分：PCCES 標單欄位為項次 / 項目及說明 / 單位 / 數量 / 單價 / 複價 / 備註（PCCES 編碼）；估驗請款計價單採鐵道局格式公式 **應付 H = (C 估驗計價款 + D 物調 − E 扣款 − F 保留款 − G 扣回預付款)**，保留款以 (C+D−E) 計，預付款自完成達 20% 起至 80% 依比例扣回；進捨位由契約規範，本平台預設四捨五入至整數元並明確顯示規則。物調門檻 2.5% 為常見契約概念值，可依契約調整。

## 範例與案例驗證

內建範例「市區排水改善工程」依公開工程標單結構建構，**為示範資料、非機關正式資料**，格式參考鐵道局估驗請款計價單。範例含「多一元」情境：三項試驗費各 3 × 333.50 = 1,000.5 元，逐項四捨五入各為 1,001 元、加總 3,003 元；若以未進捨位總額 3,001.5 元一次四捨五入則為 3,002 元，差 1 元。平台採逐項加總（3,003），並顯示差額檢核；匯入複價若寫 1,000 元會被「複價不一致」檢核抓出（`cargo test` 驗證）。

範例第 6 期驗證數值（`cargo test` 斷言）：

| 項目 | 金額（元） |
|---|---:|
| 契約直接工程費 | 10,920,594 |
| 契約間接工程費（8%） | 873,648 |
| 契約金額（含營業稅 5%） | 12,383,954 |
| 本期直接工程費 | 2,473,549 |
| 本期間接工程費（8%） | 197,884 |
| 本期營業稅（5%） | 133,572 |
| C 估驗計價款 | 2,805,005 |
| D 物調（指數 100→103.8，超出門檻 1.3%） | 34,729 |
| E 扣款 | 15,000 |
| F 保留款（5% × (C+D−E)=2,824,734） | 141,237 |
| G 扣回預付款（累計進度 54.2979%） | 467,501 |
| **H 本期應付** | **2,215,996** |
| 累計估驗計價款 | 6,724,222 |

## API

- `GET /api/health`、`GET /api/example`
- `POST /api/calc`：傳入完整 state，回傳逐項與 C/D/E/F/G/H、檢核警告（金額皆整數元）
- `POST /api/import`：`{format: auto|csv|tsv|xml, content}` 回傳工項與警告
- `POST /api/export`：回傳估驗單 CSV
- `GET/PUT /api/state`：後端 JSON 持久化（固定檔名、原子寫入、結構與數值驗證）

## Telegram 查詢與推播範例

[`telegram/`](telegram/) 提供標準函式庫 Python Bot 範例：`/status`、`/calc`、`/items`、`/warnings` 指令查詢與估驗變更訂閱推播。token 只走環境變數、chat id 白名單，詳見 [telegram/README.md](telegram/README.md)。

## 限制

- PCCES XML 為寬容解析常見標籤/屬性，非官方 schema 驗證；特殊版式請先轉 CSV 核對
- 物調以單一指數、未稅小計為基礎的簡化模型；分項指數、材料別調整請以 D 手動覆寫或依契約另計
- 契約金額自動計算假設標單未含營業稅（直接＋間接＋稅）；已含稅或另有項目者請用契約金額覆寫
- 進捨位預設四捨五入至元；契約另有規範（截尾、進位至十元等）者須自行核對，結果應經監造與機關核定

---

## English

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE) [![Release](https://img.shields.io/github/v/release/thorughbred78ai-svg/taiwan-valuation-payment)](https://github.com/thorughbred78ai-svg/taiwan-valuation-payment/releases) [![Rust](https://img.shields.io/badge/Rust-axum-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)

![Screenshot](docs/screenshot.png)

**Quick start:** `git clone https://github.com/thorughbred78ai-svg/taiwan-valuation-payment.git && cd taiwan-valuation-payment && cargo run --release`, then open <http://127.0.0.1:8913>. Prebuilt Linux x86_64 binary: [Releases](https://github.com/thorughbred78ai-svg/taiwan-valuation-payment/releases).

Creator: HHHuang. License: MIT OR Apache-2.0 (see LICENSE). **Unofficial tool, not affiliated with any agency; valuation results require supervisor and agency approval and must not be the sole basis for payment, deduction, or liability decisions.**

Single Rust axum service (binds `127.0.0.1:8913`, front end embedded in the binary, no external libraries/CDN, works offline, no API key):

- **Exact money (no hidden extra dollar)**: all money is integer TWD yuan computed with i128; no floating point anywhere in the money path. Quantity is fixed-point 4 decimals, unit price 2, percent 4 (integer scaling). **Each line amount is rounded half-up to whole yuan and every total is the sum of the rounded lines**, never recomputed from aggregate quantity; the difference from rounding the raw total once is shown explicitly, including a 1-yuan difference. Cumulative amount = previous + period, summed per period
- **BOQ import**: paste CSV / TSV (paste directly from Excel), file import, or PCCES XML (tolerant parsing of common tags and attributes, Chinese and English); save Excel files as CSV (UTF-8) first. PCCES columns: No, Item, Unit, Quantity, Unit price, Amount, Note, PCCES code; without a header row the PCCES default column order is used with a warning
- **Price locking**: contract unit prices lock automatically after import; unlock, relock, and every price change (old -> new) are logged
- **Completed quantities**: enter period quantity or cumulative quantity, converted automatically when switching
- **Indirect cost**: computed from a configurable percentage of direct cost; an imported indirect-cost item is cross-checked against the ratio (warning beyond 0.1% or 1 yuan) and never double-counted
- **Valuation formula** (Railway Bureau valuation-sheet format): payable **H = C + D - E - F - G**; C valuation amount (direct + indirect + 5% VAT), D price-index adjustment, E deductions, F retainage on **C+D-E** (configurable %), G advance-payment recovery (proportional from 20% to 80% completion, configurable bounds, never over-recovers or goes negative)
- **Price-index adjustment**: index change beyond a threshold (default 2.5%, configurable) applied to the pre-tax subtotal; downward adjustments likewise; D can be overridden manually
- **Validation warnings**: cumulative quantity over contract, imported amount differing from round(qty x price), indirect-ratio deviation, quantity decimals over 4 / price decimals over 2, inconsistent price decimal places, cumulative valuation over contract amount, negative period quantity, negative payable
- **Valuation sheet**: browser print / PDF (line detail plus C/D/E/F/G/H) and CSV export
- **Period history**: snapshots in localStorage plus backend JSON persistence (`data/state.json`, `/api/state`), with any-two-period comparison
- **Bilingual UI**: Traditional Chinese / English instant switching (dictionary i18n, localStorage), including warnings and the printed sheet
- **Deployment**: systemd user socket activation (`systemd/`) with 600-second idle exit (`IDLE_TIMEOUT_SECS=0` disables); mimalloc is the default feature (`--no-default-features` reverts)

## Research notes (design basis)

Foreign references informed the design only; no code was copied: constructelligence-lab/construction-mcp (MIT, pay-app error-check concept), os-construction/construction-calcs (MIT, retainage / AIA G702 formula concept), KaiserIIII/construction-cost-analyzer (BOQ structure concept). Taiwan side: PCCES BOQ columns are No / Item / Unit / Quantity / Unit price / Amount / Note (PCCES code); the valuation sheet follows the Railway Bureau formula **H = (C valuation + D price adjustment - E deductions - F retainage - G advance recovery)**, retainage on (C+D-E), advance recovered proportionally from 20% to 80% completion; rounding follows the contract, defaulting here to half-up to whole yuan with the rule displayed. The 2.5% index threshold is a common contract concept value and is configurable.

## Example and case verification

The built-in "urban drainage improvement" example is **synthetic demo data built from public BOQ structure, not official agency data**; its format follows the Railway Bureau valuation sheet. It includes the "one extra dollar" case: three test-fee lines of 3 x 333.50 = 1,000.5 each round to 1,001 per line (sum 3,003), while rounding the raw total 3,001.5 once gives 3,002 — a 1-yuan difference. The platform uses the per-line sum (3,003), displays the difference check, and flags an imported amount of 1,000 as inconsistent (`cargo test` verified).

Example period 6 verified values (asserted in `cargo test`):

| Item | Amount (TWD) |
|---|---:|
| Contract direct cost | 10,920,594 |
| Contract indirect cost (8%) | 873,648 |
| Contract amount (incl. 5% VAT) | 12,383,954 |
| Period direct cost | 2,473,549 |
| Period indirect cost (8%) | 197,884 |
| Period VAT (5%) | 133,572 |
| C Valuation amount | 2,805,005 |
| D Price adjustment (index 100 -> 103.8, 1.3% beyond threshold) | 34,729 |
| E Deductions | 15,000 |
| F Retainage (5% x (C+D-E)=2,824,734) | 141,237 |
| G Advance recovery (54.2979% complete) | 467,501 |
| **H Payable this period** | **2,215,996** |
| Cumulative valuation | 6,724,222 |

## API

- `GET /api/health`, `GET /api/example`
- `POST /api/calc`: full state in, per-line results plus C/D/E/F/G/H and warnings out (integer yuan)
- `POST /api/import`: `{format: auto|csv|tsv|xml, content}` returns items and warnings
- `POST /api/export`: valuation-sheet CSV
- `GET/PUT /api/state`: backend JSON persistence (fixed filename, atomic write, structural and numeric validation)

## Telegram query & push example

[`telegram/`](telegram/) contains a standard-library Python bot example: `/status`, `/calc`, `/items`, `/warnings` queries plus valuation-change subscription pushes. Token via environment only, chat-ID allow-list; see [telegram/README.md](telegram/README.md).

## Limitations

- PCCES XML parsing is tolerant of common tags/attributes, not official schema validation; convert unusual layouts to CSV and verify
- Price adjustment is a simplified single-index model on the pre-tax subtotal; per-material indices should use the manual D override or contract-specific calculation
- Automatic contract amount assumes the BOQ excludes VAT (direct + indirect + tax); use the contract-amount override otherwise
- Rounding defaults to half-up to whole yuan; contracts specifying truncation or other rules must be checked separately, and results require supervisor and agency approval

<!-- related-projects -->
## 相關專案 / Related projects

- 台灣水資源開放系列入口 / Taiwan Water Open Series portal: https://github.com/thorughbred78ai-svg/taiwan-water-open-series
- 全部公開專案 / All public projects: https://github.com/thorughbred78ai-svg?tab=repositories
- 創作者 / Creator: HHHuang（MIT License）


## AI Agent / Skill / MCP

AI Agent 使用說明見 [SKILL.md](SKILL.md)（用途、觸發時機、端點表、curl 範例、限制與安全）；完整 API 說明見 [docs/API.md](docs/API.md)；MCP 調用方式（本 repo 未內建 MCP server，以 HTTP 呼叫或通用 wrapper 映射）見 [mcp/README.md](mcp/README.md)。服務本機位址 `http://127.0.0.1:8913`，呼叫前先 `curl http://127.0.0.1:8913/api/health`。

For AI agents: see [SKILL.md](SKILL.md), [docs/API.md](docs/API.md), and [mcp/README.md](mcp/README.md) (no built-in MCP server; call the local HTTP API at `http://127.0.0.1:8913` or map it with a generic wrapper).

## Bind address / 綁定位址

By default the server binds `127.0.0.1` on its default port. Set `PORT` to change the port, or `BIND_ADDR=host:port` to override the full bind address (e.g. `BIND_ADDR=127.0.0.1:9000`). If the address is already in use, the program prints an error and exits non-zero. Binding a non-loopback address exposes the service to your network — do so only intentionally.

預設綁定 `127.0.0.1` 與預設埠。可用 `PORT` 改埠，或以 `BIND_ADDR=host:port` 覆寫完整綁定位址（例如 `BIND_ADDR=127.0.0.1:9000`）。位址已被占用時，程式會印出錯誤並以非零狀態退出。綁定非 loopback 位址會將服務暴露於網路，請僅在有意為之時使用。

## Batch C flagship parity / 旗艦比照改版 (2026-12-31, unreleased / 未發布)

- 日夜主題：Primer 色票 + Linear 字體/圓角/陰影，右下角切換鈕（附加 CSS/JS，
  不改原版面結構與操作），localStorage `hhhuang-theme`，預設跟隨系統。
  Day/night Primer+Linear theme via additive CSS/JS; original layout/operations unchanged.
- 六語 UI（部分翻譯）：繁體中文/English/日本語/한국어/Français/Deutsch，
  僅 AI 狀態卡與主要文案；未譯內容維持繁中/英文並如實標示。README 另有
  ja/ko/fr/de 摘要存根（非全文）。Six-language UI is partial, labelled honestly.
- 本機 AI 狀態卡：`GET /api/ai/status`、`POST /api/ai/start|stop`（僅切換本服務
  AI 閘門，不啟停共用 Ollama）；負載/溫度自動降載（≥85°C 小模型、≥90°C 延後
  推論且不升級雲端）；讀不到負載/溫度 = `cannot_judge`，不代表閒置/安全。
  AI 輸出需專家最終判斷，不取代專業判斷。
- 證據/PMTiles 標示：`GET /api/evidence` 公布證據類別（observed/satellite/
  model/registry/statistics/cannot_judge）；本套非 GIS 圖磚服務，PMTiles 不適用，明示 cannot_judge，不假造。
- 離線行為：本機服務（127.0.0.1:8913）可離線啟動；CDN/圖磚/上游即時資料
  需連網，斷網時可能空白、缺漏或過期，不得視為即時或安全結論
  （cannot_judge ≠ 安全）。未提供 service worker（除非本套另有說明）。
  Offline: local service starts offline; CDN/tiles/upstream data need connectivity.
- 截圖：docs/screenshot.png（本批以本機 headless Chromium 重拍，見 FLAGSHIP-PARITY）。
- 授權/作者：MIT · HHHuang。無密鑰、無個資；金鑰一律由使用者本機填入。
