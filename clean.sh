rm -rf /tmp/pincer-clone && git clone . /tmp/pincer-clone && cd /tmp/pincer-clone
cargo build --release && cargo test