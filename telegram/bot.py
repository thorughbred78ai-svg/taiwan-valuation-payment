#!/usr/bin/env python3
"""Telegram query/push example for taiwan-valuation-payment.

Standard library only. The bot token is read from the environment and is
never stored in this repository. Only chat IDs listed in
TELEGRAM_ALLOWED_CHAT_IDS may query data or subscribe to pushes;
unauthorized chats can only use /id.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys
import time
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any

API_BASE = os.environ.get("VALUATION_API_BASE", "http://127.0.0.1:8913").rstrip("/")
STATE_PATH = Path(os.environ.get(
    "TELEGRAM_STATE_PATH",
    str(Path(__file__).resolve().parent / "telegram_subscriptions.json"),
))
PUSH_INTERVAL_SECS = int(os.environ.get("TELEGRAM_PUSH_INTERVAL_SECS", "1800"))
MAX_MESSAGE = 3900
PUSH_HEADING = "🔔 估驗工項/檢核更新（{scope}）"

HELP = '台灣公共工程線上估驗請款 / Taiwan public-works valuation & payment\n/status - 平台狀態與本期估驗設定\n/calc - 本期估驗彙總（C/D/E/F/G/H、進度）\n/items [關鍵字] - 估驗工項查詢\n/warnings - 估驗檢核警告\n/subscribe [關鍵字] - 訂閱工項數量/檢核警告變更推播\n/unsubscribe - 取消訂閱\n/subscriptions - 查看訂閱\n/id - 顯示 chat id（設定白名單用）\n也可直接輸入：狀態、估驗、工項、警告\n金額為平台試算（整數元），正式請款以契約與機關核定為準。'
ALIASES = {'狀態': '/status', '估驗': '/calc', '工項': '/items', '警告': '/warnings'}


def allowed_chat_ids() -> set[str]:
    raw = os.environ.get("TELEGRAM_ALLOWED_CHAT_IDS", "")
    return {part.strip() for part in raw.split(",") if part.strip()}


def is_authorized(chat_id: Any) -> bool:
    return str(chat_id) in allowed_chat_ids()


def api_get(path: str, params: dict[str, Any] | None = None) -> dict[str, Any]:
    url = API_BASE + path
    if params:
        url += "?" + urllib.parse.urlencode(params)
    req = urllib.request.Request(url, headers={"Accept": "application/json"})
    with urllib.request.urlopen(req, timeout=60) as resp:
        return json.loads(resp.read().decode("utf-8"))


def api_post(path: str, payload: dict[str, Any]) -> dict[str, Any]:
    req = urllib.request.Request(
        API_BASE + path,
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json", "Accept": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=60) as resp:
        return json.loads(resp.read().decode("utf-8"))


def clip(text: str) -> str:
    return text if len(text) <= MAX_MESSAGE else text[: MAX_MESSAGE - 20] + "\n…（已截斷）"


def fingerprint(value: Any) -> str:
    raw = json.dumps(value, ensure_ascii=False, sort_keys=True, default=str)
    return hashlib.sha256(raw.encode("utf-8")).hexdigest()[:16]


def contains(keyword: str, *texts: Any) -> bool:
    if not keyword:
        return True
    needle = keyword.lower()
    return any(needle in str(t or "").lower() for t in texts)


def format_items(items: list[dict[str, Any]], heading: str, limit: int = 5) -> str:
    if not items:
        return f"{heading}\n查無符合項目。"
    body = "\n\n".join(str(item.get("body") or item.get("title") or "") for item in items[:limit])
    return clip(f"{heading}（共 {len(items)} 筆，顯示 {min(limit, len(items))} 筆）\n\n{body}")

def current_state() -> dict[str, Any]:
    return api_get("/api/state")


def money(value: Any) -> str:
    try:
        return f"{int(value):,} 元"
    except (TypeError, ValueError):
        return str(value)


def format_status() -> str:
    h = api_get("/api/health")
    state = current_state()
    s = state.get("settings") or {}
    return (
        "🧾 估驗請款平台狀態\n"
        f"服務：{h.get('service')} {h.get('version')}（{h.get('status')}）\n"
        f"工程：{s.get('project')}\n"
        f"本期：第 {s.get('period_no')} 期（{s.get('period_date')}）｜"
        f"工項 {len(state.get('items') or [])}｜{'已鎖定' if s.get('locked') else '未鎖定'}"
    )


def format_calc() -> str:
    state = current_state()
    s = state.get("settings") or {}
    r = api_post("/api/calc", state)
    return (
        f"🧾 第 {s.get('period_no')} 期估驗彙總（試算）\n"
        f"契約金額：{money(r.get('contract_amount'))}｜進度：{r.get('progress_pct')}%\n"
        f"C 本期估驗：{money(r.get('c'))}（累計 {money(r.get('cum_c'))}）\n"
        f"D 預付款扣回：{money(r.get('d'))}｜E 扣款：{money(r.get('e'))}\n"
        f"F 保留款：{money(r.get('f'))}｜G 稅額等：{money(r.get('g'))}\n"
        f"H 本期應付：{money(r.get('h'))}\n"
        f"檢核警告：{len(r.get('warnings') or [])} 則（/warnings 查看）\n"
        "正式請款以契約與機關核定為準。"
    )


def item_entry(i: dict[str, Any]) -> dict[str, Any]:
    body = (
        f"🧱 {i.get('no')} {i.get('name')}（{i.get('code')}）\n"
        f"契約量 {i.get('contract_qty')} {i.get('unit')}｜單價 {i.get('unit_price')}｜"
        f"前期 {i.get('prev_qty')}｜本期 {i.get('input_qty')}"
    )
    return {"id": "item:" + fingerprint(i), "body": body}


def warning_items(state: dict[str, Any]) -> list[dict[str, Any]]:
    r = api_post("/api/calc", state)
    items = []
    for w in r.get("warnings") or []:
        text = w if isinstance(w, str) else json.dumps(w, ensure_ascii=False)
        items.append({"id": "warning:" + fingerprint(w), "body": f"⚠️ {text}"})
    return items


def matching_items(keyword: str = "") -> list[dict[str, Any]]:
    state = current_state()
    items = [item_entry(i) for i in state.get("items") or []
             if contains(keyword, i.get("no"), i.get("code"), i.get("name"), i.get("name_en"))]
    if contains(keyword, "警告", "warning"):
        items += warning_items(state)
    elif not keyword:
        items += warning_items(state)
    return items


def handle_command(command: str, arg: str) -> str | None:
    if command == "/status":
        return format_status()
    if command == "/calc":
        return format_calc()
    if command == "/items":
        state = current_state()
        items = [item_entry(i) for i in state.get("items") or []
                 if contains(arg, i.get("no"), i.get("code"), i.get("name"), i.get("name_en"))]
        return format_items(items, f"🧱 估驗工項{('：' + arg) if arg else ''}")
    if command == "/warnings":
        items = warning_items(current_state())
        return format_items(items, "⚠️ 估驗檢核警告", limit=10) if items else "⚠️ 估驗檢核警告\n目前無警告。"
    return None


def dry_run_text() -> str:
    return format_status() + "\n\n" + format_calc()


def load_state() -> dict[str, Any]:
    if not STATE_PATH.exists():
        return {"subscriptions": {}}
    try:
        data = json.loads(STATE_PATH.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return {"subscriptions": {}}
    if not isinstance(data.get("subscriptions"), dict):
        data["subscriptions"] = {}
    return data


def save_state(state: dict[str, Any]) -> None:
    STATE_PATH.parent.mkdir(parents=True, exist_ok=True)
    tmp = STATE_PATH.with_suffix(STATE_PATH.suffix + ".tmp")
    tmp.write_text(json.dumps(state, ensure_ascii=False, indent=2), encoding="utf-8")
    tmp.replace(STATE_PATH)


def subscribe(chat_id: Any, keyword: str, state: dict[str, Any]) -> str:
    items = matching_items(keyword)
    state["subscriptions"][str(chat_id)] = {
        "keyword": keyword,
        "seen_ids": [str(item.get("id")) for item in items if item.get("id")],
    }
    save_state(state)
    scope = keyword or "全部"
    return f"已訂閱「{scope}」推播（目前 {len(items)} 筆作為基準，不補推舊資料；新增或變更時推播）。"


def new_push_messages(state: dict[str, Any]) -> list[tuple[str, str]]:
    """Return (chat_id, text) for new/changed matching items; updates state."""
    messages: list[tuple[str, str]] = []
    changed = False
    for chat_id, sub in list(state.get("subscriptions", {}).items()):
        keyword = str(sub.get("keyword") or "")
        items = matching_items(keyword)
        seen = set(sub.get("seen_ids") or [])
        fresh = [item for item in items if str(item.get("id")) not in seen]
        if fresh:
            messages.append((chat_id, format_items(
                fresh, PUSH_HEADING.format(scope=keyword or "全部"))))
        sub["seen_ids"] = [str(item.get("id")) for item in items if item.get("id")]
        changed = True
    if changed:
        save_state(state)
    return messages


def handle_text(chat_id: Any, text: str, state: dict[str, Any]) -> str:
    text = (text or "").strip()
    if text in {"/id", "id"}:
        return f"chat id: {chat_id}\n請將此值加入 TELEGRAM_ALLOWED_CHAT_IDS 後重新啟動。"
    if not is_authorized(chat_id):
        return "未授權的 chat。請先傳 /id，並由管理者加入白名單。"
    if text in ALIASES:
        text = ALIASES[text]
    parts = text.split(maxsplit=1)
    command = parts[0].split("@", 1)[0].lower() if parts else ""
    arg = parts[1].strip() if len(parts) > 1 else ""
    try:
        if command in {"/start", "/help"}:
            return HELP
        if command == "/subscribe":
            return subscribe(chat_id, arg, state)
        if command == "/unsubscribe":
            existed = state["subscriptions"].pop(str(chat_id), None) is not None
            save_state(state)
            return "已取消訂閱。" if existed else "目前沒有訂閱。"
        if command == "/subscriptions":
            sub = state["subscriptions"].get(str(chat_id))
            return f"目前訂閱：{sub.get('keyword') or '全部'}" if sub else "目前沒有訂閱。"
        result = handle_command(command, arg)
        if result is not None:
            return result
    except Exception as exc:  # keep bot alive; never echo token-bearing URLs
        return f"查詢失敗：{type(exc).__name__}。請確認本機平台已啟動（{API_BASE}）。"
    return HELP


class Telegram:
    def __init__(self, token: str):
        self.base = f"https://api.telegram.org/bot{token}"

    def call(self, method: str, payload: dict[str, Any]) -> dict[str, Any]:
        req = urllib.request.Request(
            f"{self.base}/{method}",
            data=json.dumps(payload).encode("utf-8"),
            headers={"Content-Type": "application/json"},
        )
        with urllib.request.urlopen(req, timeout=40) as resp:
            return json.loads(resp.read().decode("utf-8"))

    def send(self, chat_id: Any, text: str) -> None:
        self.call("sendMessage", {"chat_id": chat_id, "text": clip(text),
                                  "disable_web_page_preview": True})


def run_bot() -> int:
    token = os.environ.get("TELEGRAM_BOT_TOKEN", "")
    if not token:
        print("TELEGRAM_BOT_TOKEN is required", file=sys.stderr)
        return 2
    if not allowed_chat_ids():
        print("TELEGRAM_ALLOWED_CHAT_IDS is empty; only /id will answer", file=sys.stderr)
    tg = Telegram(token)
    state = load_state()
    offset = 0
    next_push = time.monotonic() + PUSH_INTERVAL_SECS
    while True:
        try:
            data = tg.call("getUpdates", {"offset": offset, "timeout": 5})
            for update in data.get("result", []):
                offset = max(offset, int(update.get("update_id", 0)) + 1)
                message = update.get("message") or {}
                chat_id = (message.get("chat") or {}).get("id")
                if chat_id is not None and message.get("text"):
                    tg.send(chat_id, handle_text(chat_id, message["text"], state))
            if time.monotonic() >= next_push:
                for chat_id, text in new_push_messages(state):
                    if is_authorized(chat_id):
                        tg.send(chat_id, text)
                next_push = time.monotonic() + PUSH_INTERVAL_SECS
        except KeyboardInterrupt:
            return 0
        except Exception as exc:
            print(f"polling error: {type(exc).__name__}", file=sys.stderr)
            time.sleep(5)


def self_test() -> int:
    os.environ["TELEGRAM_ALLOWED_CHAT_IDS"] = "123"
    state: dict[str, Any] = {"subscriptions": {}}
    assert "未授權" in handle_text(999, "/status", state)
    assert "123" in handle_text(123, "/id", state)
    assert "999" in handle_text(999, "/id", state)
    sample = [{"id": "a", "title": "示範", "body": "示範項目 body"}]
    assert "示範項目" in format_items(sample, "測試")
    # push dedup with a mocked source
    global matching_items
    original = matching_items
    try:
        matching_items = lambda keyword="": [  # noqa: E731
            {"id": "old", "body": "舊"}, {"id": "new", "body": "新項目"}]
        sub_state: dict[str, Any] = {"subscriptions": {"123": {"keyword": "", "seen_ids": ["old"]}}}
        import unittest.mock as mock
        with mock.patch(__name__ + ".save_state"):
            messages = new_push_messages(sub_state)
        assert len(messages) == 1 and "新項目" in messages[0][1]
        assert sub_state["subscriptions"]["123"]["seen_ids"] == ["old", "new"]
    finally:
        matching_items = original
    print("self-test ok")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true", help="offline logic test")
    parser.add_argument("--dry-run", action="store_true",
                        help="query local API and print, no Telegram")
    args = parser.parse_args()
    if args.self_test:
        return self_test()
    if args.dry_run:
        print(dry_run_text())
        return 0
    return run_bot()


if __name__ == "__main__":
    raise SystemExit(main())
