use allblue::{serial::SerialEndpoint, ALLBlue};
use std::{
    io::{BufRead, BufReader, Write},
    time::Duration,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("Pass a serial port path")?;
    let ch = ALLBlue::open(SerialEndpoint::new(path, 115_200))?;
    let mut io = ch
        .stdio_builder()
        .read_timeout(Some(Duration::from_secs(3)))
        .build();
    io.write_all(b"STATUS\r\n")?;
    let mut line = String::new();
    BufReader::new(io).read_line(&mut line)?;
    print!("{line}");
    Ok(())
}
