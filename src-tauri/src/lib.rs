use serde::Serialize;
use std::{
    net::ToSocketAddrs,
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::State;
use tokio::time::timeout;
use tokio_modbus::{client::Context, prelude::*};

const DEFAULT_TIMEOUT_MS: u64 = 2_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RegisterArea {
    Coils,
    DiscreteInputs,
    HoldingRegisters,
    InputRegisters,
}

impl RegisterArea {
    fn api_name(self) -> &'static str {
        match self {
            Self::Coils => "coils",
            Self::DiscreteInputs => "discreteInputs",
            Self::HoldingRegisters => "holdingRegisters",
            Self::InputRegisters => "inputRegisters",
        }
    }

    fn max_quantity(self) -> u16 {
        match self {
            Self::Coils | Self::DiscreteInputs => 2_000,
            Self::HoldingRegisters | Self::InputRegisters => 125,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModbusStatus {
    connected: bool,
    endpoint: Option<String>,
    unit_id: Option<u8>,
    timeout_ms: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReadResponse {
    area: String,
    start: u16,
    quantity: u16,
    bits: Option<Vec<bool>>,
    registers: Option<Vec<u16>>,
    elapsed_ms: u128,
    timestamp: String,
    status: ModbusStatus,
}

struct ModbusSession {
    host: String,
    port: u16,
    unit_id: u8,
    timeout_ms: u64,
    client: Option<Context>,
}

impl ModbusSession {
    fn new(
        host: String,
        port: u16,
        unit_id: u8,
        timeout_ms: u64,
        client: Option<Context>,
    ) -> Self {
        Self {
            host,
            port,
            unit_id,
            timeout_ms,
            client,
        }
    }

    fn endpoint(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    fn status(&self) -> ModbusStatus {
        ModbusStatus {
            connected: true,
            endpoint: Some(self.endpoint()),
            unit_id: Some(self.unit_id),
            timeout_ms: Some(self.timeout_ms),
        }
    }

    async fn disconnect(mut self) {
        if let Some(mut client) = self.client.take() {
            let _ = client.disconnect().await;
        }
    }

    async fn read(&mut self, area: RegisterArea, start: u16, quantity: u16) -> Result<RawRead, String> {
        let client = self
            .client
            .as_mut()
            .ok_or_else(|| "Modbus connection is not available".to_string())?;

        let read = async {
            match area {
                RegisterArea::Coils => client
                    .read_coils(start, quantity)
                    .await
                    .map_err(|error| format!("Read coils failed: {error}"))?
                    .map(RawRead::Bits)
                    .map_err(|error| format!("Modbus exception: {error}")),
                RegisterArea::DiscreteInputs => client
                    .read_discrete_inputs(start, quantity)
                    .await
                    .map_err(|error| format!("Read discrete inputs failed: {error}"))?
                    .map(RawRead::Bits)
                    .map_err(|error| format!("Modbus exception: {error}")),
                RegisterArea::HoldingRegisters => client
                    .read_holding_registers(start, quantity)
                    .await
                    .map_err(|error| format!("Read holding registers failed: {error}"))?
                    .map(RawRead::Registers)
                    .map_err(|error| format!("Modbus exception: {error}")),
                RegisterArea::InputRegisters => client
                    .read_input_registers(start, quantity)
                    .await
                    .map_err(|error| format!("Read input registers failed: {error}"))?
                    .map(RawRead::Registers)
                    .map_err(|error| format!("Modbus exception: {error}")),
            }
        };

        timeout(Duration::from_millis(self.timeout_ms), read)
            .await
            .map_err(|_| format!("Read timed out after {} ms", self.timeout_ms))?
    }
}

enum RawRead {
    Bits(Vec<bool>),
    Registers(Vec<u16>),
}

#[derive(Default)]
struct ModbusState {
    session: Mutex<Option<ModbusSession>>,
}

impl ModbusState {
    fn status(&self) -> ModbusStatus {
        match self.session.lock() {
            Ok(guard) => guard
                .as_ref()
                .map(ModbusSession::status)
                .unwrap_or_else(disconnected_status),
            Err(_) => disconnected_status(),
        }
    }
}

#[tauri::command]
async fn connect_modbus_tcp(
    state: State<'_, ModbusState>,
    host: String,
    port: u16,
    unit_id: u8,
    timeout_ms: Option<u64>,
) -> Result<ModbusStatus, String> {
    let host = host.trim().to_string();
    validate_connection_request(&host, port)?;

    let timeout_ms = timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS).clamp(100, 30_000);
    let mut addresses = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|error| format!("Could not resolve {host}:{port}: {error}"))?;
    let address = addresses
        .next()
        .ok_or_else(|| format!("Could not resolve {host}:{port}"))?;

    let client = timeout(
        Duration::from_millis(timeout_ms),
        tcp::connect_slave(address, Slave(unit_id)),
    )
    .await
    .map_err(|_| format!("Connection timed out after {timeout_ms} ms"))?
    .map_err(|error| format!("Connection failed: {error}"))?;

    let new_session = ModbusSession::new(host, port, unit_id, timeout_ms, Some(client));
    let status = new_session.status();
    let old_session = replace_session(&state, Some(new_session))?;

    if let Some(session) = old_session {
        session.disconnect().await;
    }

    Ok(status)
}

#[tauri::command]
async fn disconnect_modbus_tcp(state: State<'_, ModbusState>) -> Result<ModbusStatus, String> {
    let old_session = replace_session(&state, None)?;

    if let Some(session) = old_session {
        session.disconnect().await;
    }

    Ok(disconnected_status())
}

#[tauri::command]
fn get_modbus_status(state: State<'_, ModbusState>) -> ModbusStatus {
    state.status()
}

#[tauri::command]
async fn read_modbus_range(
    state: State<'_, ModbusState>,
    area: String,
    start: u16,
    quantity: u16,
) -> Result<ReadResponse, String> {
    let area = parse_register_area(&area)?;
    validate_read_request(area, start, quantity)?;

    let mut session = take_session(&state)?;
    let started = Instant::now();
    let read_result = session.read(area, start, quantity).await;
    let elapsed_ms = started.elapsed().as_millis();
    let status = session.status();
    restore_session(&state, session)?;

    let raw = read_result?;
    let (bits, registers) = match raw {
        RawRead::Bits(values) => (Some(values), None),
        RawRead::Registers(values) => (None, Some(values)),
    };

    Ok(ReadResponse {
        area: area.api_name().to_string(),
        start,
        quantity,
        bits,
        registers,
        elapsed_ms,
        timestamp: current_timestamp(),
        status,
    })
}

fn parse_register_area(area: &str) -> Result<RegisterArea, String> {
    match area {
        "coils" => Ok(RegisterArea::Coils),
        "discreteInputs" => Ok(RegisterArea::DiscreteInputs),
        "holdingRegisters" => Ok(RegisterArea::HoldingRegisters),
        "inputRegisters" => Ok(RegisterArea::InputRegisters),
        _ => Err(format!("Unsupported Modbus area: {area}")),
    }
}

fn validate_connection_request(host: &str, port: u16) -> Result<(), String> {
    if host.is_empty() {
        return Err("Host is required".to_string());
    }

    if port == 0 {
        return Err("Port must be between 1 and 65535".to_string());
    }

    Ok(())
}

fn validate_read_request(area: RegisterArea, start: u16, quantity: u16) -> Result<(), String> {
    if quantity == 0 {
        return Err("Quantity must be at least 1".to_string());
    }

    let max_quantity = area.max_quantity();
    if quantity > max_quantity {
        return Err(format!(
            "{} supports a maximum quantity of {}",
            area.api_name(),
            max_quantity
        ));
    }

    let end = start as u32 + quantity as u32 - 1;
    if end > u16::MAX as u32 {
        return Err("Requested range exceeds address 65535".to_string());
    }

    Ok(())
}

fn replace_session(
    state: &State<'_, ModbusState>,
    session: Option<ModbusSession>,
) -> Result<Option<ModbusSession>, String> {
    let mut guard = state
        .session
        .lock()
        .map_err(|_| "Modbus session lock is poisoned".to_string())?;
    Ok(std::mem::replace(&mut *guard, session))
}

fn take_session(state: &State<'_, ModbusState>) -> Result<ModbusSession, String> {
    let mut guard = state
        .session
        .lock()
        .map_err(|_| "Modbus session lock is poisoned".to_string())?;
    guard
        .take()
        .ok_or_else(|| "No active Modbus TCP connection".to_string())
}

fn restore_session(state: &State<'_, ModbusState>, session: ModbusSession) -> Result<(), String> {
    let mut guard = state
        .session
        .lock()
        .map_err(|_| "Modbus session lock is poisoned".to_string())?;
    *guard = Some(session);
    Ok(())
}

fn disconnected_status() -> ModbusStatus {
    ModbusStatus {
        connected: false,
        endpoint: None,
        unit_id: None,
        timeout_ms: None,
    }
}

fn current_timestamp() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().to_string())
        .unwrap_or_else(|_| "0".to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(ModbusState::default())
        .invoke_handler(tauri::generate_handler![
            connect_modbus_tcp,
            disconnect_modbus_tcp,
            get_modbus_status,
            read_modbus_range
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_supported_register_areas() {
        assert_eq!(parse_register_area("coils").unwrap(), RegisterArea::Coils);
        assert_eq!(
            parse_register_area("discreteInputs").unwrap(),
            RegisterArea::DiscreteInputs
        );
        assert_eq!(
            parse_register_area("holdingRegisters").unwrap(),
            RegisterArea::HoldingRegisters
        );
        assert_eq!(
            parse_register_area("inputRegisters").unwrap(),
            RegisterArea::InputRegisters
        );
        assert!(parse_register_area("files").is_err());
    }

    #[test]
    fn validates_area_specific_read_limits() {
        assert!(validate_read_request(RegisterArea::Coils, 0, 2000).is_ok());
        assert!(validate_read_request(RegisterArea::DiscreteInputs, 0, 2001).is_err());
        assert!(validate_read_request(RegisterArea::HoldingRegisters, 0, 125).is_ok());
        assert!(validate_read_request(RegisterArea::InputRegisters, 0, 126).is_err());
        assert!(validate_read_request(RegisterArea::HoldingRegisters, 65535, 1).is_ok());
        assert!(validate_read_request(RegisterArea::HoldingRegisters, 65535, 2).is_err());
        assert!(validate_read_request(RegisterArea::Coils, 0, 0).is_err());
    }

    #[test]
    fn status_reports_connected_and_disconnected_states() {
        let disconnected = ModbusState::default().status();
        assert!(!disconnected.connected);
        assert_eq!(disconnected.endpoint, None);

        let connected = ModbusSession::new(
            "192.168.1.20".to_string(),
            502,
            7,
            1500,
            None,
        )
        .status();
        assert!(connected.connected);
        assert_eq!(connected.endpoint.as_deref(), Some("192.168.1.20:502"));
        assert_eq!(connected.unit_id, Some(7));
        assert_eq!(connected.timeout_ms, Some(1500));
    }

    #[test]
    fn disconnected_status_is_always_offline() {
        let status = disconnected_status();
        assert!(!status.connected);
        assert_eq!(status.endpoint, None);
        assert_eq!(status.unit_id, None);
        assert_eq!(status.timeout_ms, None);
    }
}
