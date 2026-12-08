#!/usr/bin/env bash
REG="$HOME/.cargo/registry/src"
WK=$(echo "$REG"/index.crates.io-*/webkit6-0.5.0/src)
echo "--- UserStyleSheet::new ---"
grep -n "pub fn new" "$WK"/auto/user_style_sheet.rs | head -5
sed -n '1,70p' "$WK"/auto/user_style_sheet.rs | grep -A12 "pub fn new"
echo "--- inject time / frames enums ---"
grep -rn "enum UserContentInjectTime" -A8 "$WK"/auto/enums.rs | head -15
grep -rn "SANDBOX_ALL_FRAMES\|UserStyleSheetTarget\|enum.*Frames" "$WK"/auto/flags.rs "$WK"/auto/enums.rs 2>/dev/null | head -10
echo "--- manager style sheet add/remove ---"
grep -n "style_sheet\|add_style" "$WK"/auto/user_content_manager.rs | head -10
echo "--- evaluate_javascript ---"
grep -n "fn evaluate_javascript" "$WK"/auto/web_view.rs | head -3
grep -A8 "fn evaluate_javascript" "$WK"/auto/web_view.rs | head -20
echo "--- script message handler ---"
grep -n "register_script_message_handler\|connect_script_message_received" "$WK"/auto/user_content_manager.rs | head -10
echo "--- JSValue getters ---"
grep -rn "fn to_string\|fn object_get_property\|fn to_bool\|fn is_string" "$WK"/auto/javascript_result.rs "$WK"/javascript_result.rs 2>/dev/null | head -10
ls "$WK" | grep -i javascript
