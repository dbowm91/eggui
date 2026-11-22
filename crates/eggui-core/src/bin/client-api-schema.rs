fn main() -> Result<(), Box<dyn std::error::Error>> {
    let destination = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "schema/client-api.schema.json".into());
    let schema = eggui_core::client_api::schema_snapshot()?;
    std::fs::write(destination, schema)?;
    Ok(())
}
