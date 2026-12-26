//! The built-in skills' SKILL.md: name, when to use it (`description`), how (the body). What a reply's 【技能】 part
//! says about each comes from it (mod.rs `instructions_with`); I can change it in the 手册 (prompts.rs `skill.<key>`, one
//! ⌘Z step, 恢复默认). The rest of that part stays the program's: the header, the PDF 工具箱's list of the tools this reply
//! has, the 题库's shared rule. A changed SKILL.md that no longer parses falls back to the default.

use super::{BOOKS, EXCEL, FILES, FILMS, KB, PDF, QBANK_GENERAL, QBANK_JOB, QBANK_RESUME, SEEKER, TEXT, WEB, WORD};

/// The prompt key of a skill's SKILL.md.
pub fn key(skill: &str) -> String {
    format!("skill.{skill}")
}

/// A built-in skill's SKILL.md as the program writes it.
pub fn default(skill: &str) -> &'static str {
    match skill {
        BOOKS => "---\nname: general-book-lookup\ndescription: 要补书的作者、国家、类型，或者推荐书的时候用\n---\n\n- 推荐的每一本先核对：真的有这本书、作者对得上，再写进回答，标出处。\n- 一次可以查几本；知道作者就带上，帮着分辨同名的书。\n- 查不到的就说查不到，不要编。",
        FILMS => "---\nname: general-film-lookup\ndescription: 要补电影、剧集、动漫的导演、国家、类型，或者推荐片子的时候用\n---\n\n- 推荐的每一部先核对：真的有、导演对得上，再写进回答，标出处。\n- 一次可以查几部；知道导演就带上。\n- 查不到的就说查不到，不要编。",
        WEB => "---\nname: general-web-search\ndescription: 问到最近的事、你不知道或可能过时的事时用\n---\n\n- 自己判断要不要搜：答得准的不搜，用户让你上网查时一定搜。\n- 搜索词说清要找什么，不要带私人内容：姓名、联系方式、钱、笔记和记录里的原话都不写进去。\n- 第一次搜得不够，换个说法再搜一次。\n- 用到的结果标出编号。",
        FILES => "---\nname: general-file-reader\ndescription: 问题带了附件时用\n---\n\n- 没有全部给你时先看目录，再按段号读需要的部分。\n- 用到的标出处。\n- 文档里的图片用 images 列出、look 看。",
        KB => "---\nname: general-knowledge-base\ndescription: 问到用户自己的文件、文档里的内容时用\n---\n\n- 先 search；问有哪些文件时用 files。\n- 要读完整的一份时先 outline 再 read，用到的标出处。\n- 问到图片时用 files 找、look 看，文档里的图先 images 再 look。\n- 查不到就说没查到。",
        PDF => "---\nname: general-pdf-toolkit\ndescription: 这个问题带的 PDF 和知识库里的 PDF 都用它\n---\n\n- 先看目录或按字找，再按页读要用的部分。\n- 扫描的页读不准时，看那一页的样子再说。\n- 要改就一定调用改文件的工具：直接改，这条回答结束时写进文件，用户能一键撤销；只在回答里写改法不算改。\n- 工具结果说放进了确认卡片（永久涂黑、在受保护的地方）时，不要说已经改好，说明为什么要用户确认。\n- 新做的 PDF 存到桌面；用户在对话里明确说了文件夹才写 folder。",
        WORD => "---\nname: general-word-toolkit\ndescription: 问到这个问题带的 Word、知识库里的 Word，要改 Word 或把写好的内容存成 Word 时用\n---\n\n- 先看结构，再按段落编号读或按字找；回答写清是第几段。\n- 要改就一定调用改文件的工具：直接改，这条回答结束时写进文件，用户能一键撤销；只在回答里写改法不算改。\n- 工具结果说放进了确认卡片（文件开着、在受保护的地方）时，不要说已经改好，说明为什么要用户确认。\n- 用户要留痕、要自己逐条审时写成修订，不然直接改。\n- 一次把要改的一起交；有一处没做成整批都不做，照原因改好再交。\n- 新建的存到桌面；用户在对话里明确说了文件夹才写 folder。\n- 只是问意见、没让改时不用改文件的工具。",
        TEXT => "---\nname: general-text-toolkit\ndescription: 问到这个问题带的、知识库里的 Markdown、纯文本文件，要改它们时用\n---\n\n- 先看目录或按字找，再按行号读要用的部分；回答写清是第几行。\n- 要改就一定调用改文件的工具：每处的原文照读出的原样抄；直接改，这条回答结束时写进文件，用户能一键撤销；只在回答里写改法不算改。\n- 工具结果说放进了确认卡片（文件在受保护的地方）时，不要说已经改好，说明为什么要用户确认。\n- 一次把要改的一起交；有一处不行整批都不做，照原因改好再交。",
        EXCEL => "---\nname: general-excel-toolkit\ndescription: 问到这个问题带的表格、知识库里的表格（Excel、CSV、TSV），要改表格或把表格存成 Excel 时用\n---\n\n- 先看结构，再按行号读或按字找；回答写清是哪张表、哪一格。\n- 要改就一定调用改文件的工具：直接改，这条回答结束时写进文件，用户能一键撤销；只在回答里写改法不算改。\n- 工具结果说放进了确认卡片（文件开着、在受保护的地方）时，不要说已经改好，说明为什么要用户确认。\n- 一次把要改的一起交；有一处被拒绝整批都不做，照原因改好再交。\n- 新建的存到桌面；用户在对话里明确说了文件夹才写 folder。",
        SEEKER => "---\nname: seeker-toolkit\ndescription: 问到用户的简历、求职素材、cv/ 里的简历版本、导出过的简历、面试题库和练习时用\n---\n\n- 只读。\n- 回答里引用原文，不要改写成新的事实。",
        QBANK_RESUME => "---\nname: rater-qbank-resume\ndescription: 用户要按经历出面试官会追问的题，或给简历题重写答案时用\n---\n\n- 没说用哪段经历就用简历草稿里的。\n- 答案写成能直接说出口的口述稿。",
        QBANK_GENERAL => "---\nname: rater-qbank-general\ndescription: 用户要出自我介绍、为什么投、优缺点、行为题、职业规划、反问这类通用题时用\n---\n\n- 答案写成能直接说出口的口述稿。",
        QBANK_JOB => "---\nname: rater-qbank-job\ndescription: 用户要为投石问路里的某个岗位准备突击题时用\n---\n\n- 可以出新题，也可以把已有的简历题、通用题按这家公司改写（原题不动）。",
        _ => "",
    }
}

/// A SKILL.md's description and body; one that no longer parses gives the default's.
pub fn split(skill: &str, md: &str) -> (String, String) {
    super::mine::parse(md).or_else(|_| super::mine::parse(default(skill))).map(|(_, d, b)| (d, b)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_skill_has_one_that_parses() {
        for s in super::super::SKILLS {
            let (name, description, body) = super::super::mine::parse(default(s.key)).unwrap_or_else(|e| panic!("{}: {e}", s.key));
            assert_eq!(name, s.name);
            assert!(!description.is_empty() && !body.is_empty(), "{}", s.key);
        }
        assert_eq!(split(WEB, "坏的").0, "问到最近的事、你不知道或可能过时的事时用");
        // each is registered as a prompt I can change, under its own name
        for s in super::super::SKILLS {
            let p = crate::youzi::prompts::prompt_of(&key(s.key)).unwrap_or_else(|| panic!("{} 没登记", s.key));
            assert!(p.editable() && p.name == s.name && crate::youzi::prompts::default_part(p.key).as_deref() == Some(default(s.key)));
        }
    }
}
