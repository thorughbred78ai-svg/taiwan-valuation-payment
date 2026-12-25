# MCP 調用說明 / MCP Invocation — taiwan-valuation-payment

台灣公共工程線上估驗請款平台 / Taiwan Public-Works Online Valuation & Payment Platform · Creator: HHHuang · MIT

## 現況（誠實標示）/ Current state

**本 repo 未內建 MCP server**，也未發布 MCP 套件。服務本體是本機 HTTP（Rust axum，`http://127.0.0.1:8913`）；AI Agent 目前應直接以 HTTP/curl 呼叫（見 [../SKILL.md](../SKILL.md) 與 [../docs/API.md](../docs/API.md)）。若你的 MCP host 需要 tool 介面，可用任一通用 HTTP-to-MCP wrapper 把下表端點逐一映射為 tool；映射是呼叫端設定，不是本 repo 提供的程式。

**This repo does not ship an MCP server.** Call the local HTTP API directly, or map the endpoints below to tools with a generic HTTP-to-MCP wrapper on the caller side.

## 建議 tool 映射 / Suggested tool mapping

| Tool 名稱（建議） | 對應 HTTP | 用途 |
|---|---|---|
| `taiwan_valuation_payment_get_api_health` | GET `/api/health` | 健康檢查 |
| `taiwan_valuation_payment_get_api_example` | GET `/api/example` | 內建範例state（示範資料） |
| `taiwan_valuation_payment_post_api_calc` | POST `/api/calc` | 估驗計算 |
| `taiwan_valuation_payment_post_api_import` | POST `/api/import` | 標單匯入 |
| `taiwan_valuation_payment_post_api_export` | POST `/api/export` | 估驗單CSV匯出 |
| `taiwan_valuation_payment_get_api_state` | GET `/api/state` | 讀後端持久化state |
| `taiwan_valuation_payment_put_api_state` | PUT `/api/state` | 寫後端持久化state（覆寫state.json） |

## Wrapper 設定要點 / Wrapper configuration notes

- Base URL 固定 `http://127.0.0.1:8913`；先以 `GET /api/health` 健康檢查，服務未啟動時回報錯誤，不要回傳假造資料。
- Tool 的 input schema 直接採 [../docs/API.md](../docs/API.md) 表格的「輸入」欄；輸出原樣回傳 JSON/CSV/GeoJSON，錯誤時回傳 HTTP 狀態碼與錯誤訊息。
- 寫入型端點（POST/PUT）若有覆寫或持久化效果，wrapper 應標示為需確認操作，不要自動重試。
- 金鑰類參數（如有）只能由使用者當次提供或經環境變數注入 wrapper，**不得**寫入 wrapper 設定檔後 commit、不得寫入本 repo 任何檔案；文件與範例一律佔位符。
- 服務僅綁 127.0.0.1；wrapper 與服務應在同一台機器，不要為了遠端 MCP 把服務改綁公網位址。

## 直接呼叫範例 / Direct call examples

```bash
curl http://127.0.0.1:8913/api/health
curl http://127.0.0.1:8913/api/example > /tmp/state.json && curl -X POST http://127.0.0.1:8913/api/calc -H 'content-type: application/json' -d @/tmp/state.json
curl -X POST http://127.0.0.1:8913/api/import -H 'content-type: application/json' -d '{"format":"csv","content":"項次,項目及說明,單位,數量,單價\n1,排水管,M,100,1200\n"}'
```

## 限制 / Limitations

- 非官方工具；估驗結果應經監造與機關核定，不得作請款/扣款/歸責唯一依據。
- PCCES XML為寬容解析非官方schema驗證；物調為單一指數簡化模型；進捨位預設四捨五入至元，契約另有規範須自行核對。
- 範例為示範資料非機關正式資料。
