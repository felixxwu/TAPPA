//! The authored tables (cars, engines, weather, regions, parts) as data, loaded from `config/catalogue/*.json`.

use crate::Value;

#[derive(Clone, Debug)]
pub struct Catalogue {
    pub cars: Vec<Value>,
    pub engines: Vec<Value>,
    pub weather: Vec<Value>,
    pub regions: Vec<Value>,
    /// `boosts`, `tires` and `kits`: the parts the shops sell and the config fields each one writes.
    pub parts: Value,
    /// Engine layout name -> crank angles.
    pub firing: Value,
    /// Config fields that scale tyre grip per surface; a car fielding resets them to 1.0.
    pub tire_axes: Vec<String>,
}

fn table(text: &str) -> Value {
    Value::from_json(&serde_json::from_str(text).expect("catalogue json parses"))
}

fn rows(text: &str) -> Vec<Value> {
    table(text).as_list().expect("catalogue is a list").to_vec()
}

impl Catalogue {
    pub fn authored() -> Catalogue {
        let tables = table(include_str!("../../../config/catalogue/tables.json"));
        Catalogue {
            cars: rows(include_str!("../../../config/catalogue/cars.json")),
            engines: rows(include_str!("../../../config/catalogue/engines.json")),
            weather: rows(include_str!("../../../config/catalogue/weather.json")),
            regions: rows(include_str!("../../../config/catalogue/regions.json")),
            parts: table(include_str!("../../../config/catalogue/parts.json")),
            firing: tables.get("firing").expect("tables has firing").clone(),
            tire_axes: tables.get("tire_axes").and_then(Value::as_list).expect("tables has tire_axes").iter().map(|v| v.as_str().unwrap().to_string()).collect(),
        }
    }

    pub fn by_id<'a>(rows: &'a [Value], id: &str) -> Option<&'a Value> {
        rows.iter().find(|r| r.get("id").and_then(Value::as_str) == Some(id))
    }
}
