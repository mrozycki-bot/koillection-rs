use yew::prelude::*;

/// Drawings of the interface, on a grid of 24 × 24 with lines in the colour of the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Box,
    Branch,
    Chart,
    Check,
    Checklist,
    Clock,
    Close,
    Copy,
    Delete,
    Down,
    Download,
    Edit,
    Folder,
    Grid,
    Heart,
    Info,
    Leave,
    Left,
    List,
    Lock,
    Menu,
    More,
    Photo,
    Plus,
    Print,
    Public,
    Reload,
    Right,
    Search,
    Shield,
    Signature,
    Sliders,
    Swap,
    Tag,
    Tool,
    Up,
    Upload,
    User,
    Users,
    Warning,
}

impl Icon {
    fn path(self) -> &'static str {
        match self {
            Self::User => "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4 21c0-5 3-7 8-7s8 2 8 7",
            Self::Tool => "M4 20l8-8M14 4a5 5 0 0 0-3 7l2 2a5 5 0 0 0 7-6l-3 3-3-1-1-3z",
            Self::Tag => "M4 4h8l8 8-8 8-8-8zM8.5 8.5h.01",
            Self::Sliders => "M4 7h10M18 7h2M4 17h2M10 17h10M16 9a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM8 19a2 2 0 1 0 0-4 2 2 0 0 0 0 4z",
            Self::Signature => "M4 18c4 0 5-12 8-12s-2 12 1 12 3-5 7-5",
            Self::Shield => "M12 3l8 3v6c0 5-4 8-8 9-4-1-8-4-8-9V6z",
            Self::Search => "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM16 16l5 5",
            Self::Right => "M9 5l7 7-7 7",
            Self::Photo => "M4 7h4l1.5-2h5L16 7h4v12H4zM12 16a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7z",
            Self::Menu => "M4 7h16M4 12h16M4 17h16",
            Self::Left => "M15 5l-7 7 7 7",
            Self::Leave => "M10 4H4v16h6M15 8l4 4-4 4M19 12H9",
            Self::Heart => "M12 20S4 15 4 9a4 4 0 0 1 8-1 4 4 0 0 1 8 1c0 6-8 11-8 11z",
            Self::Folder => "M3 6h7l2 2h9v11H3z",
            Self::Delete => "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13",
            Self::Down => "M6 9l6 6 6-6",
            Self::Download => "M12 4v11M7 11l5 5 5-5M4 20h16",
            Self::Edit => "M4 20l1-4L16 5l3 3L8 19z",
            Self::Grid => "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z",
            Self::List => "M4 6h16M4 12h16M4 18h16",
            Self::Up => "M6 15l6-6 6 6",
            Self::Copy => "M8 8h12v12H8zM4 16V4h12",
            Self::Clock => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7v5l3 2",
            Self::Checklist => "M9 5H5v15h14V5h-4M9 3h6v4H9zM8.5 13l2.5 2.5 4.5-4.5",
            Self::Chart => "M4 20V10M10 20V4M16 20v-8M21 20H3",
            Self::Branch => "M6 3v12M6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM18 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM18 9c0 6-7 4-11 7",
            Self::Print => "M7 8V3h10v5M7 17H4V8h16v9h-3M7 14h10v7H7z",
            Self::Box => "M4 8h16v12H4zM3 4h18v4H3zM10 12h4",
            Self::Check => "M5 13l4 4L19 7",
            Self::Close => "M6 6l12 12M18 6L6 18",
            Self::Info => "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 11v5M12 8h.01",
            Self::Lock => "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3",
            Self::More => "M5 12h.01M12 12h.01M19 12h.01",
            Self::Plus => "M12 5v14M5 12h14",
            Self::Public => "M14 4h6v6M20 4l-9 9M18 14v6H4V6h6",
            Self::Reload | Self::Swap => "M4 8h15l-4-4M20 16H5l4 4",
            Self::Upload => "M12 16V5M7 9l5-5 5 5M4 20h16",
            Self::Users => {
                "M9 11a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM3 20c0-4 2-6 6-6s6 2 6 6M16 5a3 3 0 0 1 0 6\
                 M18 14c2 1 3 3 3 6"
            }
            Self::Warning => "M12 4l9 16H3zM12 10v4M12 17h.01",
        }
    }
}

/// Icons only decorate: what they mean must also be there as text, visible or not.
impl From<Icon> for Html {
    fn from(icon: Icon) -> Self {
        let stroke_width = if icon == Icon::More { "3.2" } else { "1.8" };
        html! {
            <svg
                class="i"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width={stroke_width}
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
            >
                <path d={icon.path()} />
            </svg>
        }
    }
}

/// The fish of the logo.
pub fn view_logo() -> Html {
    html! {
        <svg class="logo" viewBox="0 0 48 48" aria-hidden="true">
            <path
                fill="#fff"
                d="M8 40c-3-9 3-13 8-16C24 19 26 14 25 6c9 3 14 12 10 21-3 8-10 11-17 10-4-1-7 1-10 3z"
            />
            <path
                fill="#ff7a6b"
                d="M27 8c6 3 9 9 8 15-5 1-9-3-8-15zM17 25c5-1 8 2 7 7-5 2-9-1-7-7z"
            />
            <circle cx="29" cy="12" r="1.6" fill="#1d2524" />
        </svg>
    }
}
