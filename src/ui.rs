// ============================================================================
// FILE: src/ui.rs
// STATUS: PEMUAT ASET WEB UI TERPADU (UI Modul 3 Lisa + Login & RBAC Modul 2)
// ============================================================================
// File HTML, CSS, dan JS berada di folder `web/` dan disematkan langsung ke binary
// menggunakan `include_str!` agar selalu siap jalan saat `cargo run` dijalankan.
// ============================================================================

pub const DASHBOARD_HTML: &str = include_str!("../web/index.html");
pub const DASHBOARD_CSS: &str = include_str!("../web/style.css");
pub const DASHBOARD_JS: &str = include_str!("../web/script.js");
