//! Product-native plugin controls. Every container explicitly states its geometry.
use bmcbl_plugin_api::{
    Align, Container, SelectOption, TextNode, TextSizeToken, ThemeToken, View, ViewNode, ViewStyle,
    default_style, option,
};
pub fn column() -> Container {
    View::column()
        .padding(0)
        .gap(8)
        .align(Align::Stretch)
        .full_width()
}
pub fn row() -> Container {
    View::row()
        .padding(0)
        .gap(8)
        .align(Align::Center)
        .full_width()
}
pub fn button_row() -> Container {
    View::row().padding(0).gap(8).align(Align::Center)
}
pub fn paragraph(s: impl Into<String>) -> View {
    View::node(ViewNode::Text(TextNode {
        text: s.into(),
        style: ViewStyle {
            full_width: true,
            ..default_style()
        },
    }))
}
pub fn secondary(s: impl Into<String>) -> View {
    View::node(ViewNode::Text(TextNode {
        text: s.into(),
        style: ViewStyle {
            full_width: true,
            color: Some(ThemeToken::SecondaryText),
            text_size: TextSizeToken::Small,
            ..default_style()
        },
    }))
}
pub fn inline_label(s: impl Into<String>) -> View {
    View::node(ViewNode::Text(TextNode {
        text: s.into(),
        style: ViewStyle {
            emphasis: true,
            ..default_style()
        },
    }))
}
pub fn muted_inline(s: impl Into<String>) -> View {
    View::node(ViewNode::Text(TextNode {
        text: s.into(),
        style: ViewStyle {
            color: Some(ThemeToken::SecondaryText),
            text_size: TextSizeToken::Small,
            ..default_style()
        },
    }))
}
pub fn feedback(s: impl Into<String>, error: bool) -> View {
    if !error {
        return secondary(s);
    }
    View::node(ViewNode::Text(TextNode {
        text: s.into(),
        style: ViewStyle {
            full_width: true,
            color: Some(ThemeToken::Danger),
            text_size: TextSizeToken::Small,
            ..default_style()
        },
    }))
}
pub fn strong(s: impl Into<String>) -> View {
    View::node(ViewNode::Text(TextNode {
        text: s.into(),
        style: ViewStyle {
            full_width: true,
            emphasis: true,
            ..default_style()
        },
    }))
}
pub fn choice(label: &str, action: &str, values: Vec<SelectOption>, selected: &str) -> View {
    View::select(label, action, values, Some(selected.to_owned()))
}
pub fn choice_full(label: &str, action: &str, values: Vec<SelectOption>, selected: &str) -> View {
    View::select_full(label, action, values, Some(selected.to_owned()))
}
const LANGS: &[(&str, &str)] = &[
    ("简体中文", "zh_CN"),
    ("繁体中文", "zh_TW"),
    ("英语（美国）", "en_US"),
    ("英语（英国）", "en_GB"),
    ("日语", "ja_JP"),
    ("韩语", "ko_KR"),
    ("法语", "fr_FR"),
    ("德语", "de_DE"),
    ("西班牙语", "es_ES"),
    ("俄语", "ru_RU"),
    ("葡萄牙语（巴西）", "pt_BR"),
    ("意大利语", "it_IT"),
    ("波兰语", "pl_PL"),
    ("荷兰语", "nl_NL"),
    ("土耳其语", "tr_TR"),
    ("印尼语", "id_ID"),
    ("泰语", "th_TH"),
    ("乌克兰语", "uk_UA"),
];
pub fn languages(source: bool) -> Vec<SelectOption> {
    let mut v = Vec::new();
    if source {
        v.push(option("自动检测", "auto"))
    }
    v.extend(LANGS.iter().map(|(label, value)| option(*label, *value)));
    v.push(option("其他语言…", "custom"));
    v
}
pub fn lang_name(s: &str) -> &str {
    if s == "auto" {
        return "自动检测";
    }
    LANGS
        .iter()
        .find(|(_, code)| *code == s)
        .map(|(name, _)| *name)
        .unwrap_or(s)
}
