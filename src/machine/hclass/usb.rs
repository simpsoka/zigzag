//! The H|Class on its USB cable. It has one interface with a bulk endpoint
//! each way, and needs no driver on a Mac or Linux. (On Linux the person
//! must be allowed to open it, and Windows must have WinUSB for it: see
//! docs/machines.md.)

use super::session::{Link, NotFound};
use super::{PRODUCT, VENDOR};
use anyhow::{Context, Result, anyhow, ensure};
use nusb::transfer::{Buffer, Bulk, ControlIn, ControlType, In, Out, Recipient};
use nusb::{Endpoint, Interface, MaybeFuture};
use std::time::Duration;

const QUICK: Duration = Duration::from_secs(1);
const SLOW: Duration = Duration::from_secs(5);

pub struct Cable {
    interface: Interface,
    from: Endpoint<Bulk, In>,
    to: Endpoint<Bulk, Out>,
}

/// Whether one is plugged in and on.
pub fn plugged_in() -> bool {
    nusb::list_devices().wait().is_ok_and(|mut l| l.any(|d| d.vendor_id() == VENDOR && d.product_id() == PRODUCT))
}

impl Cable {
    pub fn connect() -> Result<Cable> {
        let device = nusb::list_devices()
            .wait()
            .context("looking for USB devices")?
            .find(|d| d.vendor_id() == VENDOR && d.product_id() == PRODUCT)
            .ok_or(NotFound)?
            .open()
            .wait()
            .context("opening the machine on USB")?;
        // (Most systems have it set up by now. One that hasn't is asked to;
        // if it can't be, claiming it says so.)
        if device.active_configuration().is_err() {
            let _ = device.set_configuration(1).wait();
        }
        let interface = device
            .claim_interface(0)
            .wait()
            .context("the machine is in use by another program, or this computer doesn't let ZigZag use it")?;
        // (Their numbers aren't the same on every machine of the family.)
        let (mut from, mut to) = (None, None);
        for e in interface.descriptor().ok_or_else(|| anyhow!("the machine doesn't say how to talk to it"))?.endpoints() {
            if e.transfer_type() == nusb::descriptors::TransferType::Bulk {
                let way = if e.address() & 0x80 != 0 { &mut from } else { &mut to };
                way.get_or_insert(e.address());
            }
        }
        let (from, to) = from.zip(to).ok_or_else(|| anyhow!("this machine doesn't talk as an H|Class does"))?;
        Ok(Cable {
            from: interface.endpoint(from).context("opening the machine on USB")?,
            to: interface.endpoint(to).context("opening the machine on USB")?,
            interface,
        })
    }
}

impl Link for Cable {
    fn control(&mut self, request: u8, value: u16, index: u16) -> Result<u8> {
        let ask = ControlIn { control_type: ControlType::Vendor, recipient: Recipient::Device, request, value, index, length: 1 };
        let r = self.interface.control_in(ask, QUICK).wait().context("the machine didn't answer")?;
        r.first().copied().ok_or_else(|| anyhow!("the machine sent an empty answer"))
    }

    fn read(&mut self) -> Result<Vec<u8>> {
        // (Every answer fits one packet.)
        let room = Buffer::new(self.from.max_packet_size().max(1));
        let r = self.from.transfer_blocking(room, SLOW).into_result().context("the machine didn't answer")?;
        Ok(r.into_vec())
    }

    fn write(&mut self, data: &[u8]) -> Result<()> {
        let done = self.to.transfer_blocking(data.to_vec().into(), SLOW);
        ensure!(done.status.is_err() || done.actual_len == data.len(), "the machine didn't take all of it");
        done.status.context("the machine didn't take it")
    }
}
