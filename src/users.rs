use crate::db::Db;
use crate::{e2s, Res};
use rusqlite::{params, OptionalExtension};
use sha2::{Digest, Sha256};

const ROUNDS: u32 = 120_000;

pub const RIGHTS: [(&str, &str); 9] = [
    ("add", "Add Vouchers"),
    ("modify", "Modify Vouchers"),
    ("delete", "Delete / Cancel Vouchers"),
    ("masters", "Add / Modify Masters"),
    ("mdelete", "Delete Masters"),
    ("reports", "View Reports"),
    ("company", "Modify Company"),
    ("config", "Change Configuration"),
    ("backup", "Backup / Restore Data"),
];

pub const REFUSED: &str = "You do not have the right to do this";

#[derive(Clone, Debug, PartialEq)]
pub struct User {
    pub id: i64,
    pub name: String,
    pub superuser: bool,
    pub rights: String,
}

impl User {
    pub fn may(&self, right: &str) -> bool {
        self.superuser || self.rights.split(',').any(|r| r == right)
    }
}

fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(block.map(|b| b ^ 0x36));
    parts.iter().for_each(|p| inner.update(p));
    let mut outer = Sha256::new();
    outer.update(block.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

pub fn derive(password: &[u8], salt: &[u8], rounds: u32) -> [u8; 32] {
    let mut step = hmac(password, &[salt, &1u32.to_be_bytes()]);
    let mut out = step;
    for _ in 1..rounds {
        step = hmac(password, &[&step]);
        out.iter_mut().zip(step).for_each(|(o, s)| *o ^= s);
    }
    out
}

impl Db {
    pub fn users(&self) -> Res<Vec<User>> {
        let mut s = self.conn.prepare("SELECT id,name,superuser,rights FROM app_user ORDER BY superuser DESC,name").map_err(e2s)?;
        let r = s.query_map([], |r| Ok(User { id: r.get(0)?, name: r.get(1)?, superuser: r.get(2)?, rights: r.get(3)? })).map_err(e2s)?;
        r.collect::<Result<_, _>>().map_err(e2s)
    }

    pub fn save_user(&mut self, id: i64, name: &str, password: Option<&str>, superuser: bool, rights: &str) -> Res<i64> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Enter the User Name".into());
        }
        if self.users()?.iter().any(|u| u.id != id && u.name.eq_ignore_ascii_case(name)) {
            return Err("A user with this name already exists".into());
        }
        let secret = match password {
            Some("") => return Err("Enter the Password".into()),
            Some(p) => {
                let mut salt = [0u8; 16];
                getrandom::fill(&mut salt).map_err(e2s)?;
                Some((salt, derive(p.as_bytes(), &salt, ROUNDS)))
            }
            None if id == 0 => return Err("Enter the Password".into()),
            None => None,
        };
        if id == 0 {
            let (salt, hash) = secret.ok_or("Enter the Password")?;
            self.conn.execute("INSERT INTO app_user(name,salt,hash,rounds,superuser,rights) VALUES(?,?,?,?,?,?)", params![name, salt, hash, ROUNDS, superuser, rights]).map_err(e2s)?;
            return Ok(self.conn.last_insert_rowid());
        }
        self.conn.execute("UPDATE app_user SET name=?,superuser=?,rights=? WHERE id=?", params![name, superuser, rights, id]).map_err(e2s)?;
        if let Some((salt, hash)) = secret {
            self.conn.execute("UPDATE app_user SET salt=?,hash=?,rounds=? WHERE id=?", params![salt, hash, ROUNDS, id]).map_err(e2s)?;
        }
        Ok(id)
    }

    pub fn delete_user(&mut self, id: i64) -> Res<()> {
        self.conn.execute("DELETE FROM app_user WHERE id=? AND superuser=0", [id]).map_err(e2s)?;
        Ok(())
    }

    pub fn remove_users(&mut self) -> Res<()> {
        self.conn.execute("DELETE FROM app_user", []).map_err(e2s)?;
        Ok(())
    }

    pub fn login(&self, name: &str, password: &str) -> Res<Option<User>> {
        let found: Option<(Vec<u8>, Vec<u8>, u32, User)> = self
            .conn
            .query_row("SELECT salt,hash,rounds,id,name,superuser,rights FROM app_user WHERE name=?", [name.trim()], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, User { id: r.get(3)?, name: r.get(4)?, superuser: r.get(5)?, rights: r.get(6)? }))
            })
            .optional()
            .map_err(e2s)?;
        Ok(found.filter(|f| derive(password.as_bytes(), &f.0, f.2).as_slice() == f.1).map(|f| f.3))
    }
}
