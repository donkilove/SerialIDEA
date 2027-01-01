//! Modbus RTU, unit 1. The serial worker may write part of an ADU or several
//! at once. Bound assembly to one RTU frame and discard stale fragments.

use super::{Device, MAX_PENDING};
use crate::codec::crc16_modbus;
use std::{
    io,
    time::{Duration, Instant},
};

const MAX_ADU: usize = 256;
const ILLEGAL_FUNCTION: u8 = 1;
const ILLEGAL_ADDRESS: u8 = 2;
const ILLEGAL_VALUE: u8 = 3;

pub(super) struct Slave {
    request: Vec<u8>,
    last_write: Option<Instant>,
    registers: [u16; 128],
    coils: [bool; 2000],
}

impl Default for Slave {
    fn default() -> Self {
        Self {
            request: Vec::with_capacity(MAX_ADU),
            last_write: None,
            registers: std::array::from_fn(|i| 100 + i as u16),
            coils: [false; 2000],
        }
    }
}

impl Device {
    pub(super) fn receive_rtu(&mut self, data: &[u8]) -> io::Result<()> {
        let slave = self.modbus.get_or_insert_with(Default::default);
        // Allow split writes across several 5 ms polls, but do not let a
        // truncated request poison the next interactive send.
        if slave
            .last_write
            .is_some_and(|at| at.elapsed() >= Duration::from_millis(100))
        {
            slave.clear_request();
        }
        slave.last_write = Some(Instant::now());
        for &byte in data {
            slave.request.push(byte);
            if !slave.complete() {
                continue;
            }
            let result = slave.reply(MAX_PENDING - self.pending.len());
            slave.clear_request();
            self.pending.extend(result?);
        }
        Ok(())
    }
}

impl Slave {
    pub(super) fn clear_request(&mut self) {
        self.request.clear();
    }

    fn complete(&self) -> bool {
        let len = match self.request.get(1) {
            None => return false,
            Some(0x0F | 0x10) => {
                let Some(&bytes) = self.request.get(6) else {
                    return false;
                };
                9 + usize::from(bytes)
            }
            Some(0x01..=0x06) => 8,
            Some(0x07 | 0x0B | 0x0C | 0x11) => 4,
            // A custom unsupported function can also be sent without data.
            Some(_) if self.request.len() == 4 && crc16_modbus(&self.request) == 0 => 4,
            _ => 8,
        };
        self.request.len() == len.min(MAX_ADU)
    }

    fn reply(&mut self, available: usize) -> io::Result<Vec<u8>> {
        let frame = &self.request;
        let unit = frame[0];
        let function = frame[1];
        let write = matches!(function, 0x05 | 0x06 | 0x0F | 0x10);
        if unit > 1 || (unit == 0 && !write) || crc16_modbus(frame) != 0 {
            return Ok(Vec::new());
        }
        // Reserve the acknowledgement before mutating a writable bank.
        if unit == 1 && write && available < 8 {
            return Err(io::Error::other("模拟设备接收缓冲已满"));
        }
        let mut reply = Vec::with_capacity(MAX_ADU);
        reply.extend_from_slice(&frame[..2]);
        let result = self.execute(&mut reply);
        if unit == 0 {
            return Ok(Vec::new()); // broadcast writes never send an acknowledgement
        }
        if let Err(code) = result {
            reply.truncate(1);
            reply.extend_from_slice(&[function | 0x80, code]);
        }
        reply.extend_from_slice(&crc16_modbus(&reply).to_le_bytes());
        if reply.len() > available {
            return Err(io::Error::other("模拟设备接收缓冲已满"));
        }
        Ok(reply)
    }

    fn execute(&mut self, reply: &mut Vec<u8>) -> Result<(), u8> {
        let frame = &self.request;
        let function = frame[1];
        if !matches!(function, 0x01..=0x06 | 0x0F | 0x10) {
            return Err(ILLEGAL_FUNCTION);
        }
        let start = usize::from(u16::from_be_bytes([frame[2], frame[3]]));
        let value = u16::from_be_bytes([frame[4], frame[5]]);
        let count = usize::from(value);
        let range = start..start + count;

        match function {
            0x01 | 0x02 => {
                if !(1..=2000).contains(&count) {
                    return Err(ILLEGAL_VALUE);
                }
                let bits = self.coils.get(range).ok_or(ILLEGAL_ADDRESS)?;
                reply.push(count.div_ceil(8) as u8);
                reply.resize(3 + count.div_ceil(8), 0);
                for (i, &coil) in bits.iter().enumerate() {
                    let on = if function == 0x01 {
                        coil
                    } else {
                        (start + i).is_multiple_of(2)
                    };
                    reply[3 + i / 8] |= u8::from(on) << (i % 8);
                }
            }
            0x03 | 0x04 => {
                if !(1..=125).contains(&count) {
                    return Err(ILLEGAL_VALUE);
                }
                let words = self.registers.get(range).ok_or(ILLEGAL_ADDRESS)?;
                reply.push((count * 2) as u8);
                for (i, &holding) in words.iter().enumerate() {
                    let word = if function == 0x03 {
                        holding
                    } else {
                        1000 + (start + i) as u16
                    };
                    reply.extend_from_slice(&word.to_be_bytes());
                }
            }
            0x05 => {
                let on = match value {
                    0x0000 => false,
                    0xFF00 => true,
                    _ => return Err(ILLEGAL_VALUE),
                };
                *self.coils.get_mut(start).ok_or(ILLEGAL_ADDRESS)? = on;
            }
            0x06 => {
                *self.registers.get_mut(start).ok_or(ILLEGAL_ADDRESS)? = value;
            }
            0x0F => {
                let bytes = &frame[7..frame.len() - 2];
                if !(1..=1968).contains(&count) || bytes.len() != count.div_ceil(8) {
                    return Err(ILLEGAL_VALUE);
                }
                let bits = self.coils.get_mut(range).ok_or(ILLEGAL_ADDRESS)?;
                for (i, coil) in bits.iter_mut().enumerate() {
                    *coil = bytes[i / 8] & (1 << (i % 8)) != 0;
                }
            }
            0x10 => {
                let bytes = &frame[7..frame.len() - 2];
                if !(1..=123).contains(&count) || bytes.len() != count * 2 {
                    return Err(ILLEGAL_VALUE);
                }
                let words = self.registers.get_mut(range).ok_or(ILLEGAL_ADDRESS)?;
                for (word, &pair) in words.iter_mut().zip(bytes.as_chunks::<2>().0) {
                    *word = u16::from_be_bytes(pair);
                }
            }
            _ => unreachable!(),
        }
        if function >= 0x05 {
            reply.extend_from_slice(&frame[2..6]);
        }
        Ok(())
    }
}
