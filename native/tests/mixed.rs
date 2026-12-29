use anyhow::Result;
use bedrock_l10n_native::language::{Mask, hint, warning};
#[test]
fn mixed_scripts_and_protected_values() -> Result<()> {
    let s = "Open the gate。鍵を探して。欢迎 %1，§aminecraft:stone§r @p 42";
    assert_eq!(hint(s), "混合：拉丁字母与日语假名");
    let m = Mask::new(s);
    assert!(!m.text.contains("minecraft:stone"));
    assert!(!m.text.contains("@p"));
    let cn = m
        .text
        .replace("Open the gate。鍵を探して。欢迎", "打开门，找到钥匙。欢迎");
    let out = m.restore(cn)?;
    assert!(out.contains("§aminecraft:stone§r @p 42"));
    assert!(warning(s, &out, "zh_CN").is_none());
    assert!(warning(s, "打开门，鍵を探して。", "zh_CN").is_some());
    assert!(warning(s, "Open the gate，寻找钥匙。", "zh_CN").is_some());
    assert!(m.restore("译文".into()).is_err());
    assert_eq!(hint("入口"), "汉字，中日文需结合语境");
    Ok(())
}
