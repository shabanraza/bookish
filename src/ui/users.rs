use super::sheet::*;
use crate::db::Db;
use crate::users::{User, RIGHTS};
use crate::Res;

fn secret(key: &'static str, label: &str, y: f32) -> Fld {
    Fld::new(key, label, K::Password).at(10.0, y, 200.0, 220.0)
}

fn named(value: &str, y: f32) -> Fld {
    Fld::new("name", "User Name", K::Text).val(value).at(10.0, y, 200.0, 220.0)
}

pub fn auth_sheet(db: &Db) -> Res<Sheet> {
    let owner = db.users()?.into_iter().find(|u| u.superuser);
    let head = vec![
        Fld::new("auth", "User Authentication Required", K::YesNo).val(if owner.is_some() { "Y" } else { "N" }).at(10.0, 4.0, 200.0, 40.0),
        named(owner.as_ref().map_or("", |u| &u.name), 30.0),
        secret("password", "Password", 56.0),
        secret("recheck", "Re-check Password", 82.0),
    ];
    let mut s = Sheet::new(What::Auth, "User Authentication", head, vec![]);
    s.id = owner.map_or(0, |u| u.id);
    Ok(s)
}

pub fn user_sheet(user: Option<&User>) -> Sheet {
    let mut head = vec![named(user.map_or("", |u| &u.name), 4.0), secret("password", "Password", 30.0), secret("recheck", "Re-check Password", 56.0)];
    for (n, (key, label)) in RIGHTS.iter().enumerate() {
        let on = user.map_or(*key == "add", |u| u.may(key));
        head.push(Fld::new(key, label, K::YesNo).val(if on { "Y" } else { "N" }).at(10.0, 92.0 + 26.0 * n as f32, 200.0, 40.0));
    }
    let mut s = Sheet::new(What::User, if user.is_some() { "Modify User" } else { "Add User" }, head, vec![]);
    s.id = user.map_or(0, |u| u.id);
    s
}

pub fn pick_sheet() -> Sheet {
    Sheet::new(What::UserPick, "Modify User", vec![Fld::new("user", "Select User", K::Pick(Src::Users)).at(10.0, 10.0, 110.0, 220.0)], vec![])
}

pub fn login_sheet() -> Sheet {
    let head = vec![Fld::new("name", "User Name", K::Text).at(10.0, 10.0, 110.0, 220.0), Fld::new("password", "Password", K::Password).at(10.0, 40.0, 110.0, 220.0)];
    Sheet::new(What::Login, "Login", head, vec![])
}

pub fn password(s: &Sheet) -> Res<Option<&str>> {
    let (p, again) = (s.text("password"), s.text("recheck"));
    if p != again {
        return Err("Password and Re-check Password do not match".into());
    }
    Ok(Some(p).filter(|p| !p.is_empty()))
}

pub fn rights(s: &Sheet) -> String {
    RIGHTS.iter().filter(|r| s.yes(r.0)).map(|r| r.0).collect::<Vec<_>>().join(",")
}
