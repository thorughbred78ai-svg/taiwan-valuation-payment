import os
import unittest
from unittest.mock import patch

os.environ["TELEGRAM_ALLOWED_CHAT_IDS"] = "123"
import bot


class BotTest(unittest.TestCase):
    def test_whitelist_and_id(self):
        state = {"subscriptions": {}}
        self.assertIn("未授權", bot.handle_text(999, "/status", state))
        self.assertIn("999", bot.handle_text(999, "/id", state))
        self.assertIn("123", bot.handle_text(123, "/id", state))

    def test_format_items(self):
        text = bot.format_items(
            [{"id": "a", "body": "示範項目 body"}], "測試")
        self.assertIn("示範項目", text)
        self.assertIn("查無", bot.format_items([], "測試"))

    def test_push_only_new(self):
        state = {"subscriptions": {"123": {"keyword": "", "seen_ids": ["old"]}}}
        items = [{"id": "old", "body": "舊"}, {"id": "new", "body": "新項目"}]
        with patch.object(bot, "matching_items", return_value=items), \
             patch.object(bot, "save_state"):
            messages = bot.new_push_messages(state)
        self.assertEqual(len(messages), 1)
        self.assertIn("新項目", messages[0][1])
        self.assertEqual(state["subscriptions"]["123"]["seen_ids"], ["old", "new"])
        # second round: nothing new, deduped
        with patch.object(bot, "matching_items", return_value=items), \
             patch.object(bot, "save_state"):
            self.assertEqual(bot.new_push_messages(state), [])


if __name__ == "__main__":
    unittest.main()
