//! Wire records shared by the devserver and native shell. Unknown additive
//! fields (e.g. the transport's timezone) remain forward-compatible.
use super::json::Json;

trait Field: Sized {
    const TS: &'static str;
    fn read(value: Option<&Json>) -> Option<Self>;
    fn write(self) -> Option<Json>;
}
impl Field for String {
    const TS: &'static str = "string";
    fn read(v: Option<&Json>) -> Option<Self> {
        v?.as_str().map(str::to_owned)
    }
    fn write(self) -> Option<Json> {
        Some(self.into())
    }
}
impl Field for bool {
    const TS: &'static str = "boolean";
    fn read(v: Option<&Json>) -> Option<Self> {
        if let Some(Json::Bool(b)) = v {
            Some(*b)
        } else {
            None
        }
    }
    fn write(self) -> Option<Json> {
        Some(self.into())
    }
}
impl Field for u32 {
    const TS: &'static str = "number";
    fn read(v: Option<&Json>) -> Option<Self> {
        match v? {
            Json::Num(n) if (0.0..=u32::MAX as f64).contains(n) && n.fract() == 0.0 => {
                Some(*n as u32)
            }
            _ => None,
        }
    }
    fn write(self) -> Option<Json> {
        Some(self.into())
    }
}
impl<T: Field> Field for Option<T> {
    const TS: &'static str = T::TS;
    fn read(v: Option<&Json>) -> Option<Self> {
        match v {
            None => Some(None),
            _ => T::read(v).map(Some),
        }
    }
    fn write(self) -> Option<Json> {
        self.and_then(Field::write)
    }
}
pub(crate) trait Record: Sized {
    fn decode(value: &Json) -> Result<Self, String>;
    fn json(self) -> Json;
}
macro_rules! record {
    ($name:ident { $( $field:ident : $ty:ty ),* $(,)? }) => {
        #[cfg_attr(any(test,feature="ipc-codegen"),derive(ts_rs::TS))]
        #[cfg_attr(any(test,feature="ipc-codegen"),ts(optional_fields))]
        pub(crate) struct $name { $(pub(crate) $field: $ty),* }
        impl Record for $name {
            fn decode(value:&Json) -> Result<Self,String> {
                let Json::Obj(_fields) = value else { return Err("IPC: ожидался объект".into()) };
                Ok(Self { $($field: <$ty as Field>::read(_fields.iter().find(|(k,_)| k==stringify!($field)).map(|(_,v)|v)).ok_or_else(|| format!("IPC: неверное поле «{}» ({})", stringify!($field), <$ty as Field>::TS))?),* })
            }
            fn json(self) -> Json {
                let out = Json::obj();
                $(let out = if let Some(value) = self.$field.write() {out.with(stringify!($field),value)} else {out};)*
                out
            }

        }
    }
}
record!(NoArgs {});
record!(AppInfo { edition_marker: String, version: String, build: String, data_dir: String, exe: String, guide_path: Option<String> });
record!(OpenPath { path: String, select: Option<bool> });
record!(Opened {
    ok: bool,
    copy: bool
});
record!(SaveText { path: String, text: String, bom: Option<bool> });
record!(Saved { path: String });
record!(WorkImage { id: String, page: u32, preview: Option<bool> });
record!(Image {src: String, path: Option<String>, transcript: Option<String>});

// These are wire discriminants, not locale-dependent names of installed applications.
macro_rules! strings {
    ($name:ident { $( $variant:ident : $literal:literal ),+ }) => {
        #[derive(PartialEq, Eq)]
        #[cfg_attr(any(test, feature="ipc-codegen"), derive(ts_rs::TS))]
        pub(crate) enum $name { $( #[cfg_attr(any(test, feature="ipc-codegen"),ts(rename=$literal))] $variant ),+ }
        impl Field for $name {
            const TS:&'static str=stringify!($name);
            fn read(v:Option<&Json>) -> Option<Self> { match v?.as_str()? { $($literal => Some(Self::$variant),)+ _ => None } }
            fn write(self) -> Option<Json> { Some(match self { $(Self::$variant => $literal,)+ }.into()) }
        }
    }
}
strings!(OfficeBackend {
    Microsoft: "microsoft"
});
strings!(OfficeKind {
    Image: "image",
    Pdf: "pdf"
});
record!(OfficeLaunch {
    confirmed: bool,
    path: String,
    source_revision: String
});
record!(OfficeLaunched {
    protected_view: bool
});
record!(OfficeView {
    confirmed: bool,
    backend: OfficeBackend,
    path: String,
    source_revision: String
});
record!(OfficeRendered {
    kind: OfficeKind,
    app: String,
    b64: String
});

/// The command's wire name and both associated record types are declared together.
/// Handler signatures below can only produce a response of the registered type.
pub(crate) trait Command {
    const NAME: &'static str;
    type Request: Record;
    type Response: Record;
    fn call<F>(value: &Json, perform: F) -> Result<Json, String>
    where
        F: FnOnce(Self::Request) -> Result<Self::Response, String>,
    {
        perform(Self::Request::decode(value)?).map(Record::json)
    }
}
macro_rules! commands {
    ($( $name:ident: $wire:literal ($req:ident) => $out:ident ),* $(,)?) => {
        $(pub(crate) struct $name;
        impl Command for $name {
            const NAME: &'static str=$wire;
            type Request=$req;
            type Response=$out;
        })*
        /// Write with the ipc_types example; CI compares bytes to catch drift.
        #[cfg(any(test,feature="ipc-codegen"))]
        pub fn typescript() -> String {
            let mut s=String::from("// Generated by evalvium-engine. Do not edit by hand.\n");
            use ts_rs::TS;
            let cfg=ts_rs::Config::default();
            for decl in [OfficeBackend::decl(&cfg),OfficeKind::decl(&cfg)] {s.push_str("export ");s.push_str(&decl);s.push('\n');}
            $(s.push_str("export ");s.push_str(&$req::decl(&cfg));s.push_str("\nexport ");s.push_str(&$out::decl(&cfg));s.push('\n');)*
            s.push_str("export interface Commands {\n");
            $(s.push_str(concat!("  ",$wire,": { request: ",stringify!($req),"; response: ",stringify!($out)," };\n"));)*
            s.push_str("}\nexport type BackendError = string;\nexport type Transport = (method: string, payload: object) => Promise<unknown>;\nexport declare function call<K extends keyof Commands>(send: Transport, method: K, payload: Commands[K]['request']): Promise<Commands[K]['response']>;\n");
            s
        }
    };
}
commands!(
    InfoCmd: "app_info"(NoArgs) => AppInfo,
    OpenCmd: "open_path"(OpenPath) => Opened,
    SaveCmd: "save_text"(SaveText) => Saved,
    ImageCmd: "work_image"(WorkImage) => Image,
    OfficeCmd: "office_reference_view"(OfficeView) => OfficeRendered,
    OfficeLaunchCmd: "office_open_original"(OfficeLaunch) => OfficeLaunched,
);
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wire_shapes_are_strict_and_additive() {
        let v = Json::obj().with("path", "/synthetic").with("tz", 300);
        assert!(OpenPath::decode(&v).unwrap().select.is_none());
        for v in [
            Json::Null,
            Json::arr(),
            Json::obj().with("path", 5),
            v.clone().with("select", "false"),
            v.clone().with("select", Json::Null),
        ] {
            assert!(OpenPath::decode(&v).is_err());
        }
        for n in [-1.0, 0.5, (u32::MAX as f64) + 1.0] {
            assert!(WorkImage::decode(&Json::obj().with("id", "example").with("page", n)).is_err());
        }
        let opened = Opened {
            ok: true,
            copy: false,
        };
        assert!(!Opened::decode(&opened.json()).unwrap().copy);
    }
    #[test]
    fn both_transports_share_the_guarded_dispatch_contract() {
        use crate::engine::{api, core::Core, edition, http::StdHttp, json::parse};
        use std::sync::Arc;
        let temp = tempfile::tempdir().unwrap();
        let core = Core::new(
            temp.path().join("profile"),
            Arc::new(StdHttp),
            Arc::new(|_, _| {}),
        );
        let send = |name: &str, value: Json| api::dispatch(&core, name, &value.to_string());
        let info = AppInfo::decode(
            &parse(&send(InfoCmd::NAME, Json::obj().with("tz", 300)).unwrap()).unwrap(),
        )
        .unwrap();
        assert_eq!(info.edition_marker, edition::MARKER);
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        let bundle = parse(include_str!("../../tauri.conf.json")).unwrap();
        assert_eq!(bundle.get("version").as_str(), Some(info.version.as_str()));
        assert!(send(OpenCmd::NAME, Json::obj().with("path", 5)).is_err());
        let path = temp
            .path()
            .join("export.txt")
            .to_string_lossy()
            .into_owned();
        assert!(send(
            SaveCmd::NAME,
            Json::obj().with("path", path.as_str()).with("text", 33)
        )
        .is_err());
        assert!(!std::path::Path::new(&path).exists());
        let saved = send(
            SaveCmd::NAME,
            SaveText {
                path: path.clone(),
                text: "example".into(),
                bom: None,
            }
            .json(),
        )
        .unwrap();
        assert_eq!(Saved::decode(&parse(&saved).unwrap()).unwrap().path, path);
        assert_eq!(std::fs::read_to_string(path).unwrap(), "example");
        if !edition::FULL {
            assert_eq!(
                send("set_app_mode", Json::obj().with("app_mode", "full")).unwrap_err(),
                edition::NEED_FULL
            );
            assert!(send("journal_add", Json::obj()).is_err());
        }
        #[cfg(feature = "journal-only")]
        assert!(send(
            ImageCmd::NAME,
            WorkImage {
                id: "fixture".into(),
                page: 0,
                preview: None
            }
            .json()
        )
        .is_err());
        #[cfg(feature = "checking-only")]
        assert_eq!(
            send("journal_set", Json::obj()).unwrap_err(),
            edition::NEED_FULL
        );
    }
    #[test]
    fn journal_mode_refuses_new_work_details_before_opening_a_profile() {
        use crate::engine::app_mode::Mode;
        for method in [
            "office_reference_view",
            "office_open_original",
            "review_passports",
        ] {
            let payload = Json::obj().with("id", "example").with("confirmed", true);
            assert!(Mode::Journal.check(method, &payload).is_err());
            assert!(Mode::Checking.check(method, &payload).is_ok());
        }
    }

    #[test]
    fn office_reference_wire_rejects_unknown_backends() {
        let v = Json::obj()
            .with("path", "/synthetic.docx")
            .with("source_revision", "0".repeat(64))
            .with("confirmed", true);
        assert!(OfficeView::decode(&v.clone().with("backend", "microsoft")).is_ok());
        assert!(OfficeView::decode(&v.clone().with("backend", "executable")).is_err());
        assert!(OfficeView::decode(&v.with("backend", "libreoffice")).is_err());
        let reply = OfficeRendered {
            kind: OfficeKind::Pdf,
            app: "LibreOffice Writer".into(),
            b64: "example".into(),
        }
        .json();
        assert_eq!(reply.get("kind").as_str(), Some("pdf"));
    }
    #[test]
    fn generated_contract_is_current() {
        assert_eq!(
            typescript(),
            include_str!("../../../ui/modules/ipc.d.mts").replace("\r\n", "\n")
        );
    }
}
