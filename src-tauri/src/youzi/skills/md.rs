//! The built-in skills' texts: when to use each (`description`, the program's) and how (`default`, the body: mine to
//! change in the 手册, prompts.rs `skill.<key>`, one ⌘Z step, 恢复默认). What a reply's 【技能】 part says about each comes
//! from them (mod.rs `instructions_with`); the rest of that part stays the program's: the header, each toolbox's tools as
//! this reply has them, the shared rules of changing files (mod.rs `file_rules`), the 题库's.
//! Before 2.2.6 a whole SKILL.md (name, description, body) was mine to change: `body` drops that head wherever one is read
//! or saved (prompts.rs).

use super::{BOOKS, EXCEL, FILES, FILMS, KB, PDF, QBANK_GENERAL, QBANK_JOB, QBANK_RESUME, SEEKER, TEXT, WEB, WORD};

/// The prompt key of a skill's body.
pub fn key(skill: &str) -> String {
    format!("skill.{skill}")
}

/// When to use a built-in skill.
pub fn description(skill: &str) -> &'static str {
    match skill {
        BOOKS => "要补书的作者、国家、类型，或者推荐书的时候用",
        FILMS => "要补电影、剧集、动漫的导演、国家、类型，或者推荐片子的时候用",
        WEB => "问到最近的事、你不知道的事、可能已经过时的事时用",
        FILES => "问题带了附件时用",
        KB => "问到 Elen 自己的文件、文档里的内容时用",
        PDF => "看或改 PDF 时用，这个问题带的和知识库里的都算",
        WORD => "看或改 Word、把写好的内容存成 Word 时用，这个问题带的和知识库里的都算",
        TEXT => "看或改 Markdown、纯文本文件时用，这个问题带的和知识库里的都算",
        EXCEL => "看或改表格（Excel、CSV、TSV）、把表格存成 Excel 时用，这个问题带的和知识库里的都算",
        SEEKER => "问到 Elen 的简历、求职素材、cv/ 里的简历版本、导出过的简历、面试题库和练习时用",
        QBANK_RESUME => "Elen 要按经历出面试官会追问的题，或给简历题重写答案时用",
        QBANK_GENERAL => "Elen 要出自我介绍、为什么投、优缺点、行为题、职业规划、反问这类通用题时用",
        QBANK_JOB => "Elen 要为投石问路里的某个岗位准备突击题时用",
        _ => "",
    }
}

/// How to use it, as the program writes it.
pub fn default(skill: &str) -> &'static str {
    match skill {
        BOOKS => "- 推荐的每一本先查到再写进回答，真的有这本书、作者对得上才算\n- 查到的标出处\n- 一次可以查几本\n- 知道作者就带上，同名的书靠它分辨\n- 查不到的就说查不到，不凭印象补",
        FILMS => "- 推荐的每一部先查到再写进回答，真的有这部、导演对得上才算\n- 查到的标出处\n- 一次可以查几部，知道导演就带上\n- 查不到的就说查不到，不凭印象补",
        WEB => "- 自己判断要不要搜\n  - 答得准的不搜\n  - Elen 让你上网查时一定搜\n- 搜索词写清要找什么，不带私人内容，因为它会发到外面的网站\n  - 姓名、联系方式、钱、笔记和记录里的原话都不写进去\n- 第一次搜得不够，换个说法再搜一次\n- 用到的结果标出编号",
        FILES => "- 内容没有全部给你时，先看目录，再按段号读要用的部分\n- 用到的标出处\n- 文档里的图片用 images 列出，再用 look 看",
        KB => "- 找内容先用 search，问有哪些文件时用 files\n- 要读完整的一份，先 outline 再 read\n- 用到的标出处\n- 问到图片时用 files 找到，再用 look 看\n  - 文档里的图先用 images 列出，再用 look 看\n- 查不到就说没查到",
        PDF => "- 先看目录或按字找，再按页读要用的部分\n- 扫描的页读不准时，看那一页的样子再说",
        WORD => "- 先看结构，再按段落编号读，或者按字找\n- 回答写清是第几段\n- Elen 要留痕、要自己逐条审时写成修订，其他时候直接改\n- Elen 只问意见、没让改时，只回答，不动文件",
        TEXT => "- 先看目录或按字找，再按行号读要用的部分\n- 回答写清是第几行",
        EXCEL => "- 先看结构，再按行号读，或者按字找\n- 回答写清是哪张表、哪一格",
        SEEKER => "- 这里的资料只读\n- 回答里引用原文，不改写成新的事实",
        QBANK_RESUME => "- 没说用哪段经历，就用简历草稿里的\n- 答案写成能直接说出口的口述稿，正常使用标点",
        QBANK_GENERAL => "- 答案写成能直接说出口的口述稿，正常使用标点",
        QBANK_JOB => "- 可以出新题\n- 也可以把已有的简历题、通用题按这家公司改写，原题不动",
        _ => "",
    }
}

/// A skill's body out of what I wrote: a SKILL.md's head (`---`, name, description, `---`) goes, anything else stays as it
/// is. A body that starts with a line of its own (`---`) isn't taken for a head: one is `key: value` lines only (or what
/// goes on from one, indented), a name or a description among them.
pub fn body(text: &str) -> &str {
    let t = text.trim();
    let mut lines = t.split_inclusive('\n');
    if lines.next().map(str::trim_end) != Some("---") {
        return t;
    }
    let (mut at, mut named) = (t.find('\n').map_or(t.len(), |i| i + 1), false);
    for l in lines {
        at += l.len();
        if l.trim_end() == "---" {
            return if named { t[at..].trim() } else { t };
        }
        let key = l.find([':', '：']).map(|i| &l[..i]).filter(|k| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        if key.is_none() && !l.trim().is_empty() && !(named && l.starts_with([' ', '\t'])) {
            return t;
        }
        named |= matches!(key, Some("name" | "description"));
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_skill_has_its_texts() {
        for s in super::super::SKILLS {
            assert!(!description(s.key).is_empty() && !default(s.key).is_empty(), "{}", s.key);
            assert_eq!(body(default(s.key)), default(s.key));
            // the body is registered as a prompt I can change, under the skill's own name; when to use it isn't in it
            let p = crate::youzi::prompts::prompt_of(&key(s.key)).unwrap_or_else(|| panic!("{} 没登记", s.key));
            assert!(p.editable() && p.name == s.name && crate::youzi::prompts::default_part(p.key).as_deref() == Some(default(s.key)));
            assert!(!default(s.key).contains(description(s.key)));
        }
    }

    #[test]
    fn a_skill_md_head_goes_and_nothing_else() {
        assert_eq!(body("---\nname: general-web-search\ndescription: 只在我说时用\n---\n\n- 只搜英文网站\n"), "- 只搜英文网站");
        assert_eq!(body("---\r\nname: x\r\ndescription: y\r\n---\r\n- 一条"), "- 一条");
        // a head that no longer parses as one (no description) is still one
        assert_eq!(body("---\nname: x\n---\n- 一条\n\n---\n\n- 二条"), "- 一条\n\n---\n\n- 二条");
        assert_eq!(body("---\nname: x\ndescription: >\n  很长的一段：\n  两行\n\nlicense: MIT\n---\n- 一条"), "- 一条");
        assert_eq!(body("---\nname: x\ndescription: y\n---\n"), "");
        for own in ["- 一条", "---\n\n- 一条\n\n---\n\n- 二条", "---\nname: x\n没有收尾", "---", "", "---\n下面是返回数据的例子\nname: 报告名称\n---\n- 保留标题", "---\nname: 报告名称\n下面是例子\n---\n- 保留标题"] {
            assert_eq!(body(own), own);
        }
    }
}
