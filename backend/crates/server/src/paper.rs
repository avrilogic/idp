//! What a mail looks like. One description ([`Paper`]) is written twice, as text
//! and as HTML, so both say the same (docu/mail.md, "What a mail is made of").
//!
//! The HTML is for mail programs, not for browsers: tables, colours at every
//! element, nothing from anywhere else. Whatever comes from outside passes
//! `escape`, and there is no other way in.

use std::fmt::Write;

use idp_core::mail::Letter;

/// Who writes: the tenant, and where its pages are.
#[derive(Clone, Debug)]
pub struct House {
    pub name: String,
    /// E.g. `https://id.example.org`. Without it a mail has no links.
    pub origin: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Paper {
    pub subject: String,
    pub head: Head,
    pub blocks: Vec<Block>,
    /// Why it came.
    pub foot: String,
    /// Whether the foot leads to the page where people choose what comes.
    pub choose: bool,
}

/// What stands on the coloured band.
#[derive(Clone, Debug)]
pub enum Head {
    /// A title, and a smaller line below it that may be empty.
    Title(String, String),
    /// A code to type, as large as it gets.
    Code(String),
}

#[derive(Clone, Debug)]
pub enum Block {
    Text(String),
    /// The same in a softer colour.
    Quiet(String),
    /// Names with their values.
    Facts(Vec<(&'static str, String)>),
    /// What somebody wrote, with its lines.
    Quote(String),
    Things(Vec<Thing>),
    /// Leads to a page of the house (`/account`) or to an address of its own.
    Button(&'static str, String),
    /// The same, and the address can be read and copied.
    Link(&'static str, String),
    /// What to do if something is wrong.
    Warn(&'static str, String),
}

/// One of several things in one mail.
#[derive(Clone, Debug)]
pub struct Thing {
    pub title: String,
    pub text: String,
    pub at: String,
}

/// The page where people choose what comes, and how.
const CHOOSE: &str = "/account/notifications";

impl Paper {
    /// Writes it both ways.
    pub fn letter(&self, house: &House) -> Letter {
        Letter {
            subject: self.subject.clone(),
            text: self.text(house),
            html: self.html(house),
        }
    }

    fn text(&self, house: &House) -> String {
        let mut parts = vec![];
        match &self.head {
            // The title is the subject already.
            Head::Title(..) => {}
            Head::Code(code) => parts.push(format!("Your code for {}:\n\n    {code}", house.name)),
        }
        for block in &self.blocks {
            parts.push(match block {
                Block::Text(t) | Block::Quiet(t) | Block::Quote(t) => t.trim().to_owned(),
                Block::Facts(all) => {
                    let all = all
                        .iter()
                        .map(|(name, value)| format!("    {name}: {value}"));
                    all.collect::<Vec<_>>().join("\n")
                }
                Block::Things(all) => {
                    let all = all
                        .iter()
                        .map(|t| format!("- {}\n  {}\n  {}", t.title, t.text, t.at));
                    all.collect::<Vec<_>>().join("\n\n")
                }
                Block::Button(label, to) | Block::Link(label, to) => match house.address(to) {
                    Some(address) => format!("{label}:\n{address}"),
                    None => continue,
                },
                Block::Warn(lead, t) => format!("{lead} {t}"),
            });
        }
        let mut foot = vec![];
        if !self.foot.is_empty() {
            foot.push(self.foot.clone());
        }
        if let (true, Some(address)) = (self.choose, house.address(CHOOSE)) {
            foot.push(format!("Choose what comes, and how: {address}"));
        }
        foot.extend(house.host().map(str::to_owned));
        if !foot.is_empty() {
            // Mail programs know this line and set apart what follows.
            parts.push(format!("-- \n{}", foot.join("\n")));
        }
        parts.join("\n\n") + "\n"
    }

    fn html(&self, house: &House) -> String {
        let c = &LIGHT;
        let mut body = String::new();
        for (n, block) in self.blocks.iter().enumerate() {
            block.html(house, if n == 0 { 0 } else { 18 }, &mut body);
        }
        let mut foot = vec![];
        if !self.foot.is_empty() {
            foot.push(escape(&self.foot));
        }
        if let (true, Some(address)) = (self.choose, house.address(CHOOSE)) {
            let address = escape(&address);
            foot.push(format!(
                "<a href=\"{address}\" class=\"link\" style=\"color:{}\">Choose what comes, and how</a>",
                c.link
            ));
        }
        foot.extend(house.host().map(escape));
        let first = self.blocks.iter().find_map(|b| match b {
            Block::Text(t) => Some(t.as_str()),
            _ => None,
        });
        let sign = house.name.trim().chars().next().unwrap_or('i');
        format!(
            include_str!("paper.html"),
            title = escape(&self.subject),
            dark = dark(),
            preview = escape(first.unwrap_or_default()),
            page = c.page,
            card = c.card,
            line = c.line,
            mute = c.mute,
            band = c.band,
            band_fg = c.band_fg,
            sign = escape(&sign.to_uppercase().to_string()),
            name = escape(&house.name),
            head = self.head.html(),
            body = body,
            foot = foot.join("<br>"),
        )
    }
}

impl House {
    /// Only what leads to a page gets into a link.
    fn address(&self, to: &str) -> Option<String> {
        if to.starts_with("https://") || to.starts_with("http://") {
            return Some(to.to_owned());
        }
        let origin = self.origin.as_ref().filter(|_| to.starts_with('/'))?;
        Some(format!("{origin}{to}"))
    }

    fn host(&self) -> Option<&str> {
        let origin = self.origin.as_ref()?;
        origin.split_once("://").map(|(_, host)| host)
    }
}

impl Head {
    fn html(&self) -> String {
        let c = &LIGHT;
        match self {
            Head::Title(title, below) => {
                let mut html = format!(
                    "<h1 class=\"band-fg\" style=\"margin:22px 0 0;font-size:24px;line-height:1.25;\
                     font-weight:650;color:{}\">{}</h1>",
                    c.band_fg,
                    escape(title)
                );
                if !below.is_empty() {
                    html += &format!(
                        "<p class=\"band-soft\" style=\"margin:6px 0 0;font-size:14px;color:{}\">{}</p>",
                        c.band_soft,
                        escape(below)
                    );
                }
                html
            }
            Head::Code(code) => format!(
                "<p class=\"band-soft\" style=\"margin:24px 0 6px;font-size:14px;color:{}\">Your code</p>\
                 <p class=\"band-fg code\" style=\"margin:0;font-size:44px;line-height:1.1;font-weight:700;\
                 letter-spacing:3px;white-space:nowrap;color:{}\">{}</p>",
                c.band_soft,
                c.band_fg,
                escape(code)
            ),
        }
    }
}

impl Block {
    /// `above` is the space before it, in pixels.
    fn html(&self, house: &House, above: u8, to: &mut String) {
        let c = &LIGHT;
        let text = |class: &str, colour: &str, t: &str| {
            format!(
                "<p class=\"{class}\" style=\"margin:{above}px 0 0;font-size:15px;line-height:1.55;color:{colour}\">\
                 {}</p>",
                lines(t)
            )
        };
        let html = match self {
            Block::Text(t) => text("fg", c.fg, t),
            Block::Quiet(t) => text("mute", c.mute, t),
            Block::Quote(t) => format!(
                "<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" \
                 style=\"margin:{above}px 0 0\"><tr><td class=\"line fg\" style=\"padding:2px 0 2px 16px;\
                 border-left:3px solid {};font-size:15px;line-height:1.55;color:{}\">{}</td></tr></table>",
                c.line,
                c.fg,
                lines(t)
            ),
            Block::Facts(all) => {
                let row = |(name, value): &(&str, String)| {
                    format!(
                        "<tr><td class=\"line mute\" width=\"84\" valign=\"top\" style=\"padding:9px 12px 9px 0;\
                         border-top:1px solid {};color:{}\">{}</td><td class=\"line fg\" valign=\"top\" \
                         style=\"padding:9px 0;border-top:1px solid {};color:{};font-weight:600\">{}</td></tr>",
                        c.line,
                        c.mute,
                        escape(name),
                        c.line,
                        c.fg,
                        escape(value)
                    )
                };
                format!(
                    "<table width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" \
                     style=\"margin:{above}px 0 0;font-size:15px;line-height:1.45\">{}</table>",
                    all.iter().map(row).collect::<String>()
                )
            }
            Block::Things(all) => {
                let row = |(n, t): (usize, &Thing)| {
                    format!(
                        "<tr><td class=\"line\" style=\"padding:{}px 0 13px;border-top:{}px solid {}\">\
                         <div class=\"fg\" style=\"font-size:15px;font-weight:640;line-height:1.4;color:{}\">{}</div>\
                         <div class=\"mute\" style=\"margin-top:2px;font-size:14px;line-height:1.5;color:{}\">{}<br>{}\
                         </div></td></tr>",
                        if n == 0 { 0 } else { 13 },
                        u8::from(n > 0),
                        c.line,
                        c.fg,
                        escape(&t.title),
                        c.mute,
                        lines(&t.text),
                        escape(&t.at)
                    )
                };
                format!(
                    "<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" \
                     style=\"margin:{above}px 0 0\">{}</table>",
                    all.iter().enumerate().map(row).collect::<String>()
                )
            }
            Block::Button(label, link) | Block::Link(label, link) => {
                let Some(address) = house.address(link) else {
                    return;
                };
                let address = escape(&address);
                let button = format!(
                    "<table role=\"presentation\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" \
                     style=\"margin:{above}px 0 0\"><tr><td class=\"button\" bgcolor=\"{}\" \
                     style=\"border-radius:10px;background-color:{}\"><a href=\"{address}\" class=\"button-fg\" \
                     style=\"display:inline-block;padding:12px 20px;font-size:15px;font-weight:640;\
                     line-height:1.3;text-decoration:none;color:{}\">{}</a></td></tr></table>",
                    c.button,
                    c.button,
                    c.button_fg,
                    escape(label)
                );
                match self {
                    Block::Link(..) => format!(
                        "{button}<p class=\"mute\" style=\"margin:12px 0 0;font-size:13px;line-height:1.5;\
                         color:{};word-break:break-all\">Or open this address:<br><a href=\"{address}\" \
                         class=\"link\" style=\"color:{}\">{address}</a></p>",
                        c.mute, c.link
                    ),
                    _ => button,
                }
            }
            Block::Warn(lead, t) => format!(
                "<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" \
                 style=\"margin:{}px 0 0;border-collapse:separate\"><tr><td class=\"warn-bg fg\" bgcolor=\"{}\" \
                 style=\"padding:14px 16px;border-radius:12px;background-color:{};font-size:14px;line-height:1.5;\
                 color:{}\"><strong class=\"warn\" style=\"color:{}\">{}</strong> {}</td></tr></table>",
                above + 4,
                c.warn_bg,
                c.warn_bg,
                c.fg,
                c.warn,
                escape(lead),
                lines(t)
            ),
        };
        // A test looks for this too: short lines, whatever a server allows.
        let _ = writeln!(to, "{html}");
    }
}

/// The only way for text into HTML, between tags and in attributes.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn lines(text: &str) -> String {
    escape(text.trim()).replace('\n', "<br>\n")
}

/// The colours: those of the theme petrol, the first one of the web app. Mail
/// programs know no variables and no oklch, so they stand here once more; a
/// test compares them with webui/src/themes.css.
struct Colours {
    page: &'static str,
    card: &'static str,
    fg: &'static str,
    mute: &'static str,
    line: &'static str,
    band: &'static str,
    band_fg: &'static str,
    band_soft: &'static str,
    button: &'static str,
    button_fg: &'static str,
    link: &'static str,
    warn: &'static str,
    warn_bg: &'static str,
}

const LIGHT: Colours = Colours {
    page: "#eef1f1",
    card: "#ffffff",
    fg: "#09090b",
    mute: "#686872",
    line: "#e4e4e7",
    band: "#034f4a",
    band_fg: "#f1fbfa",
    band_soft: "#c3dcda",
    button: "#00786f",
    button_fg: "#f0fdfa",
    link: "#005f58",
    warn: "#8a5200",
    warn_bg: "#f7eee0",
};

const DARK: Colours = Colours {
    page: "#111113",
    card: "#18181b",
    fg: "#fafafa",
    mute: "#a3a3ae",
    line: "#2e2e32",
    band: "#12504d",
    band_fg: "#f1fbfa",
    band_soft: "#b4d3d0",
    button: "#00bba7",
    button_fg: "#001b1b",
    link: "#4fd1c1",
    warn: "#f0b04e",
    warn_bg: "#33291a",
};

/// The rules for dark mail programs. Each in its own `<style>`: a program that
/// does not know a selector drops the whole element, and no more than that.
fn dark() -> String {
    let c = &DARK;
    let ground = [
        ("page", c.page),
        ("card", c.card),
        ("band", c.band),
        ("button", c.button),
        ("warn-bg", c.warn_bg),
    ];
    let ink = [
        ("fg", c.fg),
        ("mute", c.mute),
        ("band-fg", c.band_fg),
        ("band-soft", c.band_soft),
        ("button-fg", c.button_fg),
        ("link", c.link),
        ("warn", c.warn),
    ];
    let edge = [("line", c.line), ("band", c.card)];
    let rules = |before: &str| {
        let mut css = String::new();
        for (what, all) in [
            ("background-color", &ground[..]),
            ("color", &ink[..]),
            ("border-color", &edge[..]),
        ] {
            for (class, colour) in all {
                let _ = writeln!(css, "{before}.{class}{{{what}:{colour}!important}}");
            }
        }
        css
    };
    format!(
        "<style>@media (prefers-color-scheme:dark){{\n{}}}</style>\n<style>\n{}</style>",
        rules(""),
        // Outlook on the web and on phones.
        rules("[data-ogsc] ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house() -> House {
        House {
            name: "Example <House>".into(),
            origin: Some("https://id.example.org".into()),
        }
    }

    fn paper(blocks: Vec<Block>) -> Paper {
        Paper {
            subject: "A key was made".into(),
            head: Head::Title("A key was made".into(), String::new()),
            blocks,
            foot: "Why it came.".into(),
            choose: true,
        }
    }

    fn all(text: &str) -> Vec<Block> {
        let t = || text.to_owned();
        vec![
            Block::Text(t()),
            Block::Quiet(t()),
            Block::Facts(vec![("Browser", t())]),
            Block::Quote(t()),
            Block::Things(vec![Thing {
                title: t(),
                text: t(),
                at: t(),
            }]),
            Block::Button("Look", "/account#keys".into()),
            Block::Link("Open", format!("https://id.example.org/join#{text}")),
            Block::Warn("Was it not you?", t()),
        ]
    }

    #[test]
    fn both_say_the_same() {
        let letter = paper(all("Zebra")).letter(&house());
        for (part, times) in [
            (&letter.text, 9),
            // Also in the preview, and the link to press and to read.
            (&letter.html, 12),
        ] {
            assert_eq!(part.matches("Zebra").count(), times);
            for word in [
                "https://id.example.org/account#keys",
                "https://id.example.org/account/notifications",
                "https://id.example.org/join#Zebra",
                "Was it not you?",
                "Browser",
                "Why it came.",
            ] {
                assert!(part.contains(word), "{word} in\n{part}");
            }
        }
        let code = Paper {
            head: Head::Code("4821 7390".into()),
            ..paper(vec![])
        };
        let letter = code.letter(&house());
        assert!(
            letter
                .text
                .starts_with("Your code for Example <House>:\n\n    4821 7390\n")
        );
        assert!(letter.html.contains(">4821 7390</p>"));
    }

    #[test]
    fn nothing_from_outside_becomes_html() {
        let bad = "<img src=x onerror=alert(1)>\"'&<!-- {fg}";
        let mut p = paper(all(bad));
        p.subject = bad.into();
        p.foot = bad.into();
        p.head = Head::Title(bad.into(), bad.into());
        let html = p.letter(&house()).html;
        assert!(!html.contains("<img") && !html.contains("x onerror=alert(1)>"));
        assert!(!html.contains("&<") && !html.contains("Example <House>"));
        let calm = paper(all("calm")).letter(&house()).html;
        for sign in ["<", ">"] {
            // One line of the head more, that is all.
            assert_eq!(html.matches(sign).count(), calm.matches(sign).count() + 2);
        }
        // And no link leads anywhere else.
        let p = paper(vec![Block::Button("Look", "javascript:alert(1)".into())]);
        let letter = p.letter(&house());
        assert!(!letter.html.contains("javascript") && !letter.text.contains("javascript"));
    }

    #[test]
    fn nothing_is_fetched() {
        let html = paper(all("x")).letter(&house()).html;
        for word in [
            "src=",
            "url(",
            "@import",
            "<link",
            "<img",
            "<script",
            "@font-face",
        ] {
            assert!(!html.contains(word), "{word}");
        }
        let links = html.matches("href=\"").count();
        let own = html.matches("href=\"https://id.example.org/").count();
        assert_eq!((links, own), (4, 4));
    }

    #[test]
    fn without_an_address_it_has_no_links() {
        let house = House {
            origin: None,
            ..house()
        };
        let p = paper(vec![
            Block::Text("Words".into()),
            Block::Button("Look", "/account".into()),
        ]);
        let letter = p.letter(&house);
        assert!(!letter.html.contains("href=") && !letter.text.contains("Look"));
        assert!(letter.text.contains("Words") && letter.html.contains("Words"));
    }

    /// From oklch to what mail programs know.
    fn hex(l: f64, c: f64, h: f64) -> [f64; 3] {
        let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
        let l1 = (l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
        let m1 = (l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
        let s1 = (l - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
        [
            4.076_741_662_1 * l1 - 3.307_711_591_3 * m1 + 0.230_969_929_2 * s1,
            -1.268_438_004_6 * l1 + 2.609_757_401_1 * m1 - 0.341_319_396_5 * s1,
            -0.004_196_086_3 * l1 - 0.703_418_614_7 * m1 + 1.707_614_700_9 * s1,
        ]
        .map(|x| {
            let x = x.clamp(0.0, 1.0);
            let x = match x <= 0.003_130_8 {
                true => 12.92 * x,
                false => 1.055 * x.powf(1.0 / 2.4) - 0.055,
            };
            x * 255.0
        })
    }

    #[test]
    fn the_colours_are_those_of_the_theme() {
        let css = include_str!("../../../../webui/src/themes.css").replace("\r\n", "\n");
        let rules = |begin: &str| {
            let (_, rest) = css.split_once(begin).unwrap();
            rest.split_once("\n}").unwrap().0.to_owned()
        };
        let light = rules("\n[data-theme='petrol'] {");
        let dark = rules("\n.dark [data-theme='petrol'] {");
        for (block, name, ours) in [
            (&light, "foreground", LIGHT.fg),
            (&light, "muted-foreground", LIGHT.mute),
            (&light, "border", LIGHT.line),
            (&light, "primary", LIGHT.button),
            (&light, "primary-foreground", LIGHT.button_fg),
            (&dark, "foreground", DARK.fg),
            (&dark, "muted-foreground", DARK.mute),
            (&dark, "card", DARK.card),
            (&dark, "primary", DARK.button),
            (&dark, "primary-foreground", DARK.button_fg),
        ] {
            let (_, rest) = block.split_once(&format!("--{name}: oklch(")).unwrap();
            let numbers = rest.split_once(')').unwrap().0.split(' ');
            let n: Vec<f64> = numbers.map(|n| n.parse().unwrap()).collect();
            let theirs = hex(n[0], n[1], n[2]);
            let ours = u32::from_str_radix(&ours[1..], 16).unwrap();
            for (shift, theirs) in [16, 8, 0].into_iter().zip(theirs) {
                let ours = f64::from(ours >> shift & 0xff);
                assert!(
                    (ours - theirs).abs() < 1.0,
                    "{name}: {ours} is not {theirs}"
                );
            }
        }
    }
}
