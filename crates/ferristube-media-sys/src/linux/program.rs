use zbus::interface;

pub struct Program;

#[interface(name = "org.mpris.MediaPlayer2")]
impl Program {
    #[zbus(property)]
    fn identity(&self) -> &str {
        "FerrisTube"
    }

    // By which a desktop finds the icon.
    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        "dev.deftu.FerrisTube"
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }

    fn raise(&self) {}

    fn quit(&self) {}
}
