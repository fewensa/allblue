use allblue_core::Result;

pub struct Peripheral {
    pub id: String,
    pub name: Option<String>,
    pub local_name: Option<String>,
    pub tx_power_level: Option<i16>,
    pub service_data: Vec<(String, Vec<u8>)>,
    pub rssi: i16,
    pub connectable: bool,
    pub services: Vec<String>,
    pub manufacturer: Option<Vec<u8>>,
}
pub struct Service {
    pub uuid: String,
    /// Native handle, UUID, and GATT properties for each characteristic.
    pub characteristics: Vec<(usize, String, u8)>,
}
pub enum Event {
    Power(Result<()>),
    Resetting,
    Advertisement(Peripheral),
    Connected(Result<()>),
    Disconnected,
    Services(Result<Vec<Service>>),
    Subscription(Result<()>),
    Write(Result<()>),
    Rssi(Result<i16>),
    Read(usize, Result<Vec<u8>>),
    Data(usize, Result<Vec<u8>>),
    Ready(bool),
}
