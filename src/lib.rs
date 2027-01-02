pub mod alarms;
pub mod analysis;
pub mod backup;
pub mod bank;
pub mod batch;
pub mod db;
pub mod import;
pub mod money;
pub mod pdc;
pub mod fifo;
pub mod print;
pub mod profit;
pub mod qr;
pub mod reports;
pub mod serial;
pub mod tds;
pub mod ui;
pub mod users;
pub mod valuation;
pub mod voucher;
pub mod xlsx;

pub type Res<T> = Result<T, String>;

pub fn e2s<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}
