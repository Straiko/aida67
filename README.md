# AIDA67

Быстрый VPN-клиент на Rust для **Android** и **Linux** в стиле приборной панели **AIDA64 SensorPanel** и баланса маршрутов **6/7** (`6` = туннель VPN, `7` = прямой обход Госуслуг, банков и сервисов РФ).

- **Сайт и скачивание:** https://straiko.github.io/aida67/
- **Релизы (APK / Linux):** https://github.com/Straiko/aida67/releases/latest
- **Windows:** скоро

## Возможности
- **Автообход РФ по умолчанию:** Госуслуги, ФНС, Мос.ру, Сбер, Т-Банк, ВТБ, Альфа-Банк, Газпромбанк, Mir Pay, СБП, Ozon, Wildberries, Авито, Яндекс, VK, операторы связи и LAN автоматически идут напрямую мимо VPN.
- **Простой выбор приложений без VPN:**
  - На **Android**: список установленных приложений с реальными иконками, фильтрами (`Все` / `Без VPN` / `РФ-сервисы`), категориями и поиском.
  - На **Linux**: автосканирование ярлыков из `/usr/share/applications/*.desktop` и переключение программ в 1 клик (работает через `/proc` lookup в Pure-Rust и `process_name` в `sing-box`).
- **Обмен подпиской в 1 кнопку:** кнопка «Поделиться VPN» формирует ссылку `https://straiko.github.io/aida67/#share=<base64url>` (данные остаются в `#hash` браузера и не отправляются на сервер GitHub). На сайте появляется кнопка «Добавить подписку в AIDA67» и QR-код, открывающие deep-link `aida67://share/...`.
- **Гибридное ядро на Rust:** встроенный Pure-Rust движок (`VLESS` TCP/TLS/WS, `Trojan` TLS, `Shadowsocks` AEAD, `SOCKS5`) + автоматический адаптер для `sing-box` / `xray` (VLESS+REALITY+XTLS-Vision, XHTTP, VMess, Hysteria2).
- **Быстрый пинг и телеметрия:** параллельный TCP latency-тест, автовыбор самого быстрого сервера, счётчики скорости `↓ / ↑`, трафика, аптайма и журнал движка.

## Структура репозитория
- `crates/aida67-core` — парсеры (`vless://`, `vmess://`, `trojan://`, `ss://`, `hy2://`, `socks5://`), подписки, умный обход РФ, шэринг `#share=` / `aida67://`, хранилище, пинг.
- `crates/aida67-engine` — сетевой движок (SOCKS5/HTTP inbounds, outbounds, Linux `/proc` bypass, TUN bridge, адаптер `sing-box` / `xray`).
- `crates/aida67-linux-cli` — CLI и обработчик `aida67://` (`install-desktop`).
- `crates/aida67-linux-gui` — нативный GUI на `eframe`/`egui` в тёмной теме SensorPanel.
- `crates/aida67-android-ffi` — `libaida67_android.so` (JNI-мост для Android).
- `android/` — нативный Android-клиент (`Kotlin`, `Material 3 Dark`, `VpnService`, Quick Settings Tile).
- `docs/` — сайт для GitHub Pages (`index.html`, `styles.css`, `app.js`, офлайн-генератор QR `qr.js`).

## Сборка
```bash
# Тесты Rust
cargo test --workspace

# Linux архив dist/aida67-linux-x86_64.tar.gz
./scripts/build-linux.sh

# Android APK dist/aida67-android-arm64.apk (нужны rustup target aarch64-linux-android, NDK 27, JDK 17)
./scripts/build-android.sh
```
