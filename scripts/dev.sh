#!/usr/bin/env bash
set -e
cargo build --release
V=${1:-./dev-vault}
rm -rf "$V"
target/release/nonote init "$V" --auth none --passphrase dev-only-pass
mkdir -p "$V/inbox" "$V/projects"
printf '# Demo\n\nhello nonote\n' > "$V/projects/demo.md"
printf '# Inbox\n\n- quick thought\n' > "$V/inbox/quick.md"
printf '# nonote\n\nWelcome.\n\n- Ctrl-K search\n- + new note\n' > "$V/index.md"
exec target/release/nonote serve "$V" --port 3032
