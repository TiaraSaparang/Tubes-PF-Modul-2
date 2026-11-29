// ============================================================================
// FILE: src/main.rs
// STATUS: ENTRY POINT SERVER WEB SMART SOIL IOT — MODUL 2 + UI MODUL 3
// ============================================================================

#[tokio::main]
async fn main() {
    tubes_pf_modul_2::server::run().await;
}
