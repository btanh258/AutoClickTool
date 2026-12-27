use serde::{
    Deserialize, Serialize,
    de::{self, SeqAccess, Visitor},
};
use smol_str::SmolStr;
use std::{
    fmt, fs,
    io::{self, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    KeyPress(SmolStr, f64),
    KeyRelease(SmolStr, f64),
    MouseDown((i32, i32, Button), f64),
    MouseUp((i32, i32, Button), f64),
    MouseMove((i32, i32), f64),
    MouseScroll((i32, i32, i32, i32), f64),
    MouseWheel((i32, i32, i32, i32), f64),
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub enum Button {
    #[serde(rename = "Button.left")]
    Left,
    #[serde(rename = "Button.right")]
    Right,
    #[serde(rename = "Button.middle")]
    Middle,
    #[serde(rename = "Button.x1")]
    X1,
    #[serde(rename = "Button.x2")]
    X2,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ActionKind {
    KeyPress,
    KeyRelease,
    MouseDown,
    MouseUp,
    MouseMove,
    MouseScroll,
    MouseWheel,
}

impl Action {
    pub fn time(&self) -> f64 {
        match self {
            Self::KeyPress(_, t)
            | Self::KeyRelease(_, t)
            | Self::MouseDown(_, t)
            | Self::MouseUp(_, t)
            | Self::MouseMove(_, t)
            | Self::MouseScroll(_, t)
            | Self::MouseWheel(_, t) => *t,
        }
    }
}

impl Serialize for Action {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::KeyPress(key, time) => ("key_press", key, time).serialize(serializer),
            Self::KeyRelease(key, time) => ("key_release", key, time).serialize(serializer),
            Self::MouseDown(point, time) => ("mouse_down", point, time).serialize(serializer),
            Self::MouseUp(point, time) => ("mouse_up", point, time).serialize(serializer),
            Self::MouseMove(point, time) => ("mouse_move", point, time).serialize(serializer),
            Self::MouseScroll(point, time) => ("mouse_scroll", point, time).serialize(serializer),
            Self::MouseWheel(point, time) => ("mouse_wheel", point, time).serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Action {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ActionVisitor;

        impl<'de> Visitor<'de> for ActionVisitor {
            type Value = Action;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("một hành động [tên, dữ liệu, thời điểm]")
            }

            fn visit_seq<S: SeqAccess<'de>>(self, mut row: S) -> Result<Action, S::Error> {
                let kind = row
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(0, &self))?;
                let action = match kind {
                    ActionKind::KeyPress => read_action(&mut row, Action::KeyPress),
                    ActionKind::KeyRelease => read_action(&mut row, Action::KeyRelease),
                    ActionKind::MouseDown => read_action(&mut row, Action::MouseDown),
                    ActionKind::MouseUp => read_action(&mut row, Action::MouseUp),
                    ActionKind::MouseMove => read_action(&mut row, Action::MouseMove),
                    ActionKind::MouseScroll => read_action(&mut row, Action::MouseScroll),
                    ActionKind::MouseWheel => read_action(&mut row, Action::MouseWheel),
                }?;
                if matches!(&action, Action::KeyPress(key, _) | Action::KeyRelease(key, _) if key.is_empty())
                {
                    return Err(de::Error::custom("Tên phím bị bỏ trống."));
                }
                Ok(action)
            }
        }

        fn read_action<'de, S: SeqAccess<'de>, T: Deserialize<'de>>(
            row: &mut S,
            make: impl FnOnce(T, f64) -> Action,
        ) -> Result<Action, S::Error> {
            let data = row
                .next_element()?
                .ok_or_else(|| de::Error::invalid_length(1, &ActionVisitor))?;
            let time = row
                .next_element()?
                .ok_or_else(|| de::Error::invalid_length(2, &ActionVisitor))?;
            Duration::try_from_secs_f64(time)
                .map_err(|_| de::Error::custom("Thời điểm của hành động không hợp lệ."))?;
            Ok(make(data, time))
        }

        deserializer.deserialize_tuple(3, ActionVisitor)
    }
}

// Keep existing actions in place as long recordings grow.
const ACTIONS_PER_BLOCK: usize = 2048;

#[derive(Default)]
pub struct Recording {
    blocks: Vec<Vec<Action>>,
    len: usize,
}

impl Recording {
    pub fn push(&mut self, action: Action) {
        if self.len.is_multiple_of(ACTIONS_PER_BLOCK) {
            let block = if self.blocks.is_empty() {
                Vec::new()
            } else {
                Vec::with_capacity(ACTIONS_PER_BLOCK)
            };
            self.blocks.push(block);
        }
        self.blocks.last_mut().unwrap().push(action);
        self.len += 1;
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn iter(&self) -> impl Iterator<Item = &Action> {
        self.blocks.iter().flatten()
    }
}

impl Serialize for Recording {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

impl<'de> Deserialize<'de> for Recording {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RecordingVisitor;
        impl<'de> Visitor<'de> for RecordingVisitor {
            type Value = Recording;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("một danh sách hành động")
            }

            fn visit_seq<S: SeqAccess<'de>>(self, mut rows: S) -> Result<Recording, S::Error> {
                let mut recording = Recording::default();
                while let Some(action) = rows.next_element()? {
                    recording.push(action);
                }
                Ok(recording)
            }
        }
        deserializer.deserialize_seq(RecordingVisitor)
    }
}

pub fn load_macro(path: &Path) -> Result<Recording, String> {
    let file = fs::File::open(path).map_err(|error| error.to_string())?;
    let actions: Recording =
        serde_json::from_reader(BufReader::new(file)).map_err(|error| error.to_string())?;
    if actions.is_empty() {
        return Err("Kịch bản rỗng.".into());
    }
    Ok(actions)
}

pub fn save_macro(path: &Path, actions: &Recording) -> io::Result<()> {
    // Keep the same JSON schema without indenting every coordinate and timestamp.
    save_json(path, |writer| serde_json::to_writer(writer, actions))
}

fn save_json(
    path: &Path,
    encode: impl FnOnce(&mut BufWriter<&mut tempfile::NamedTempFile>) -> serde_json::Result<()>,
) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    let mut writer = BufWriter::new(&mut temp);
    encode(&mut writer)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    drop(writer);
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

#[derive(Clone, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Config {
    pub name_1: String,
    pub path_1: PathBuf,
    pub name_2: String,
    pub path_2: PathBuf,
    pub name_3: String,
    pub path_3: PathBuf,
    #[serde(deserialize_with = "number_or_string")]
    pub loops: String,
    #[serde(deserialize_with = "number_or_string")]
    pub delay: String,
    #[serde(deserialize_with = "number_or_string")]
    pub pre_delay: String,
    pub speed: String,
    pub record_move: bool,
    pub record_scroll: bool,
    pub auto_update: bool,
}

fn number_or_string<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Field {
        Text(String),
        Number(serde_json::Number),
    }
    Ok(match Field::deserialize(deserializer)? {
        Field::Text(value) => value,
        Field::Number(value) => value.to_string(),
    })
}

impl Default for Config {
    fn default() -> Self {
        Self {
            name_1: "Slot 1".into(),
            path_1: PathBuf::new(),
            name_2: "Slot 2".into(),
            path_2: PathBuf::new(),
            name_3: "Slot 3".into(),
            path_3: PathBuf::new(),
            loops: "1".into(),
            delay: "0".into(),
            pre_delay: "3".into(),
            speed: "1x".into(),
            record_move: true,
            record_scroll: true,
            auto_update: true,
        }
    }
}

pub const CONFIG_NAME: &str = "AutoClickTool_config.json";

impl Config {
    pub fn load(path: &Path) -> io::Result<Self> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => match fs::read(CONFIG_NAME) {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
                Err(error) => return Err(error),
            },
            Err(error) => return Err(error),
        };
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        save_json(path, |writer| serde_json::to_writer_pretty(writer, self))
    }
}

pub struct Playback {
    pub loops: u64,
    pub delay: Duration,
    pub pre_delay: Duration,
    pub speed: f64,
}

impl TryFrom<&Config> for Playback {
    type Error = &'static str;

    fn try_from(config: &Config) -> Result<Self, Self::Error> {
        let seconds = |text: &str| {
            text.trim()
                .parse::<f64>()
                .ok()
                .and_then(|value| Duration::try_from_secs_f64(value).ok())
        };
        Ok(Self {
            loops: config
                .loops
                .trim()
                .parse()
                .map_err(|_| "Số vòng phải là số nguyên không âm.")?,
            delay: seconds(&config.delay).ok_or("Thời gian nghỉ phải là số giây không âm.")?,
            pre_delay: seconds(&config.pre_delay)
                .ok_or("Thời gian chờ phải là số giây không âm.")?,
            speed: match config.speed.as_str() {
                "0.5x" => 0.5,
                "2x" => 2.0,
                _ => 1.0,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_macro_round_trip() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("macro.json");
        let fixture = r#"[["key_press","Key.ctrl_l",0],["key_release","+",0.1],["mouse_down",[-20,50,"Button.x1"],1],["mouse_move",[100,50],1.1],["mouse_scroll",[100,50,0,-1],2],["mouse_up",[100,50,"Button.x1"],3]]"#;
        fs::write(&path, fixture).unwrap();
        let events = load_macro(&path).unwrap();
        save_macro(&path, &events).unwrap();
        let actual: Vec<Action> = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        let expected: Vec<Action> = serde_json::from_str(fixture).unwrap();
        assert_eq!(actual, expected);
        let encoded = serde_json::to_value(&actual).unwrap();
        assert_eq!(encoded[2][0], "mouse_down");
        assert_eq!(encoded[2][1], serde_json::json!([-20, 50, "Button.x1"]));
    }

    #[test]
    fn preserves_order_and_key_names_across_blocks() {
        let names = [
            "vk:65:0",
            "Key.ctrl_l",
            "ế",
            "legacy+long_key_name_beyond_inline_storage",
        ];
        let events: Vec<_> = (0..2 * ACTIONS_PER_BLOCK + 1)
            .map(|i| Action::KeyPress(names[i % names.len()].into(), i as f64))
            .collect();
        let json = serde_json::to_vec(&events).unwrap();
        let recording: Recording = serde_json::from_slice(&json).unwrap();
        assert_eq!(recording.len(), events.len());
        assert!(recording.iter().eq(&events));
        assert_eq!(serde_json::to_vec(&recording).unwrap(), json);
    }

    #[test]
    fn rejects_invalid_action_rows() {
        for row in [
            r#"["key_press", "", 0]"#,
            r#"["mouse_move", [1, 2], -1]"#,
            r#"["mouse_move", [1, 2, 3], 0]"#,
            r#"["mouse_move", [1, 2], 0, 1]"#,
        ] {
            assert!(serde_json::from_str::<Action>(row).is_err(), "{row}");
        }
    }

    #[test]
    fn reads_python_configuration_and_rejects_nonfinite_delays() {
        let mut config: Config = serde_json::from_str(r#"{"name_1":"Mẫu","path_1":"C:\\test.json","loops":0,"pre_delay":"2","record_move":false}"#).unwrap();
        assert_eq!(config.name_1, "Mẫu");
        assert!(!config.record_move);
        assert_eq!(Playback::try_from(&config).unwrap().loops, 0);
        config.delay = "inf".into();
        assert!(Playback::try_from(&config).is_err());
    }
}
