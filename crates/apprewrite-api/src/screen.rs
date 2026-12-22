#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Screen {
    Login,
    Home,
    Timetable,
    Modules,
    /// Library space booking (a web page inside the app, see `native_library`).
    Library,
    ModuleClasses(String),
    Attendance,
    ECard,
    Notifications,
    NotificationDetail(i64),
    Exams,
    /// The GPA calculator (tries grades, plans a cumulative GPA).
    Gpa,
    Balance,
    /// CCA points from NPal Student (a native page on iPhone, see `native_settings`).
    Cca,
    McList,
    McDetail,
    McSubmit,
    More,
    Settings,
    Colors,
    /// The Ngee Ann campus map (a native page on iPhone, see `native_settings`).
    Map,
    Diagnostics,
}

impl Screen {
    pub fn title(&self) -> &'static str {
        match self {
            Self::Login => "Sign in",
            Self::Home => "Home",
            Self::Timetable => "Timetable",
            Self::Modules => "Modules",
            Self::Library => "Library",
            Self::ModuleClasses(_) => "Module classes",
            Self::Attendance => "Attendance",
            Self::ECard => "eCard",
            Self::Notifications => "Notifications",
            Self::NotificationDetail(_) => "Notification",
            Self::Exams => "Exam Results",
            Self::Gpa => "GPA Calculator",
            Self::Balance => "Outstanding Balance",
            Self::Cca => "CCA Points",
            Self::McList => "Medical Certificates",
            Self::McDetail => "Medical Certificate Details",
            Self::McSubmit => "Submit medical certificate",
            Self::More => "More",
            Self::Settings => "Settings",
            Self::Colors => "Themes",
            Self::Map => "Campus Map",
            Self::Diagnostics => "Diagnostics",
        }
    }
}
