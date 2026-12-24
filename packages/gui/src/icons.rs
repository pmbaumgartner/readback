//! Lucide icons (ISC, assets/icons/LICENSE-lucide.txt), drawn from their SVGs and
//! tinted to the text color they sit in.
use egui::{Color32, Image, ImageSource, Response, Sense, Ui, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Icon {
    Blocks,
    BookOpenCheck,
    Bot,
    CaseSensitive,
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    CircleCheck,
    CircleQuestionMark,
    CodeXml,
    Copy,
    Hash,
    Info,
    Keyboard,
    Lightbulb,
    Locate,
    MessageSquarePlus,
    MessageSquareWarning,
    Minus,
    OctagonAlert,
    PanelLeft,
    PanelLeftClose,
    PencilLine,
    Pencil,
    Plus,
    RefreshCcw,
    Regex,
    Reply,
    Scissors,
    SunMoon,
    Trash2,
    TriangleAlert,
    Undo2,
    Upload,
    User,
    WholeWord,
    X,
}

macro_rules! svg {
    ($name:literal) => {
        ImageSource::Bytes {
            uri: std::borrow::Cow::Borrowed(concat!("bytes://icons/", $name, ".svg")),
            bytes: egui::load::Bytes::Static(include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/icons/",
                $name,
                ".svg"
            ))),
        }
    };
}

impl Icon {
    pub(crate) fn source(self) -> ImageSource<'static> {
        match self {
            Icon::Blocks => svg!("blocks"),
            Icon::BookOpenCheck => svg!("book-open-check"),
            Icon::Bot => svg!("bot"),
            Icon::CaseSensitive => svg!("case-sensitive"),
            Icon::Check => svg!("check"),
            Icon::ChevronDown => svg!("chevron-down"),
            Icon::ChevronLeft => svg!("chevron-left"),
            Icon::ChevronRight => svg!("chevron-right"),
            Icon::ChevronUp => svg!("chevron-up"),
            Icon::CircleCheck => svg!("circle-check"),
            Icon::CircleQuestionMark => svg!("circle-question-mark"),
            Icon::CodeXml => svg!("code-xml"),
            Icon::Copy => svg!("copy"),
            Icon::Hash => svg!("hash"),
            Icon::Info => svg!("info"),
            Icon::Keyboard => svg!("keyboard"),
            Icon::Lightbulb => svg!("lightbulb"),
            Icon::Locate => svg!("locate"),
            Icon::MessageSquarePlus => svg!("message-square-plus"),
            Icon::MessageSquareWarning => svg!("message-square-warning"),
            Icon::Minus => svg!("minus"),
            Icon::OctagonAlert => svg!("octagon-alert"),
            Icon::PanelLeft => svg!("panel-left"),
            Icon::PanelLeftClose => svg!("panel-left-close"),
            Icon::PencilLine => svg!("pencil-line"),
            Icon::Pencil => svg!("pencil"),
            Icon::Plus => svg!("plus"),
            Icon::RefreshCcw => svg!("refresh-ccw"),
            Icon::Regex => svg!("regex"),
            Icon::Reply => svg!("reply"),
            Icon::Scissors => svg!("scissors"),
            Icon::SunMoon => svg!("sun-moon"),
            Icon::Trash2 => svg!("trash-2"),
            Icon::TriangleAlert => svg!("triangle-alert"),
            Icon::Undo2 => svg!("undo-2"),
            Icon::Upload => svg!("upload"),
            Icon::User => svg!("user"),
            Icon::WholeWord => svg!("whole-word"),
            Icon::X => svg!("x"),
        }
    }

    /// The icon at a size, tinted.
    pub(crate) fn image(self, size: f32, color: Color32) -> Image<'static> {
        Image::new(self.source())
            .tint(color)
            .fit_to_exact_size(Vec2::splat(size))
    }

    /// Paint the icon at a size, centred on a point.
    pub(crate) fn paint(self, ui: &Ui, center: egui::Pos2, size: f32, color: Color32) {
        let r = egui::Rect::from_center_size(center, Vec2::splat(size));
        self.image(size, color).paint_at(ui, r);
    }

    /// Add the icon as a non-interactive widget.
    pub(crate) fn show(self, ui: &mut Ui, size: f32, color: Color32) -> Response {
        ui.add(self.image(size, color).sense(Sense::hover()))
    }
}
