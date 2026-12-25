# Telegram 查詢與推播範例 / Telegram query & push example

以 Python 標準函式庫（免安裝套件）串接本機 `taiwan-valuation-payment` REST API，提供 Telegram 指令查詢與訂閱推播（新增／變更去重）。

A standard-library-only Python example that connects this platform's local REST API to Telegram for command queries and subscription pushes (new/changed items, de-duplicated).

## 安全 / Security

- Bot token 只從環境變數 `TELEGRAM_BOT_TOKEN` 讀取，**不要寫入 repo、不要貼到公開聊天室**。
- 只有 `TELEGRAM_ALLOWED_CHAT_IDS` 白名單內的 chat 可查詢與訂閱；未授權者僅能用 `/id` 取得自己的 chat id。
- 訂閱狀態存於本機 `telegram/telegram_subscriptions.json`（已列入 `telegram/.gitignore`），不含 token。

The token is read only from `TELEGRAM_BOT_TOKEN`; never commit it. Only allow-listed chat IDs can query or subscribe; others can only use `/id`. Subscription state stays in a local git-ignored JSON file without the token.

## 啟動 / Run

先啟動平台（`http://127.0.0.1:8913`），向 BotFather 建立自己的 bot，然後：

```bash
export TELEGRAM_BOT_TOKEN='<your-bot-token>'
export TELEGRAM_ALLOWED_CHAT_IDS='<your chat id, comma-separated for multiple>'
python3 telegram/bot.py
```

不知道 chat id 時，先只設 token 啟動，對 bot 傳 `/id`，再把回覆值加入白名單並重新啟動。

可選環境變數：`VALUATION_API_BASE`（預設 `http://127.0.0.1:8913`）、`TELEGRAM_PUSH_INTERVAL_SECS`（推播檢查間隔，預設 1800 秒）、`TELEGRAM_STATE_PATH`。

Start the platform first, create your own bot with BotFather, then set the two environment variables above. If you do not know your chat ID, start with only the token, send `/id`, add the returned value to the allow-list, and restart.

## 指令 / Commands

| 指令 | 說明 |
|---|---|
| `/status` | 平台狀態、本期期別/日期、工項數 |
| `/calc` | 本期估驗彙總 C/D/E/F/G/H 與進度（POST /api/calc 試算） |
| `/items [關鍵字]` | 估驗工項（契約量/前期/本期/單價） |
| `/warnings` | 估驗檢核警告 |
| `/subscribe [關鍵字]` | 訂閱工項數量/檢核警告變更推播（指紋去重，以目前狀態為基準） |
| `/unsubscribe`、`/subscriptions` | 取消／查看訂閱 |
| `/id` | 顯示 chat id |

也可直接輸入「狀態」、「估驗」、「工項」、「警告」。

## 測試 / Test

```bash
python3 telegram/bot.py --self-test          # 離線邏輯測試 / offline logic test
python3 -m unittest discover -s telegram -v  # 單元測試（含 mock 推播去重）/ unit tests incl. mock push dedup
python3 telegram/bot.py --dry-run            # 查詢本機 API 並印出，不連 Telegram / query local API, no Telegram
```

## 限制 / Limitations

- 範例採 long polling、單機 JSON 狀態，適合個人／小規模使用；多人正式服務請改 webhook、資料庫與權限控管。
- 推播監看目前狀態（`/api/state`）工項數量與檢核警告的指紋變更；本範例只讀試算，不寫入狀態、不送出請款。示範資料非正式估驗。
- Long polling with a single-machine JSON state; for multi-user production use a webhook, a database, and proper access control.
- Pushes watch fingerprint changes of item quantities and check warnings in the current state (`/api/state`). Read-only trial calculation: nothing is saved or submitted for payment.
