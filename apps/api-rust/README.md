# TROSV API (Laravel Rust, thử nghiệm)

Bản chuyển của `apps/api` sang [Laravel Rust](https://github.com/laravel/rust) (beta). Cùng API, database riêng.

```bash
cp .env.example .env            # tạo sẵn database rental_rust
cargo run -- key:generate
cargo run -- migrate --force
cargo run -- db:seed --force    # tài khoản và 22 phòng mẫu
cargo run                       # http://localhost:8000
cargo run -- reverb:start       # tin nhắn thời gian thực (BROADCAST_CONNECTION=reverb)
cargo run -- schedule:work      # dọn token hết hạn
cargo test   # needs DATABASE_URL, with a user that may create databases
```

Chạy lệnh từ thư mục này: server đọc `storage/` và `database/seeders/` theo đường dẫn tương đối.
