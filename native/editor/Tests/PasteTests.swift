// Document/Paste.swift and Html.swift: what the programs one copies from put on the clipboard (shortened, the words made up),
// each with the Markdown it should be; then random rich text written as HTML and as RTF attributes, pasted and parsed again:
// every letter and how it looks.
import AppKit

private func html(_ s: String, _ want: String?, _ file: StaticString = #fileID, _ line: UInt = #line) throws {
  let got = markdown(fromHTML: s)
  if got != want { throw Failure(what: "\(file):\(line)\n--- got\n\(got ?? "nil")\n--- want\n\(want ?? "nil")") }
}
private func board(_ fill: (NSPasteboard) -> Void) -> NSPasteboard {
  let b = NSPasteboard(name: .init("pomelo.test.\(ProcessInfo.processInfo.processIdentifier)"))
  b.clearContents()
  fill(b)
  return b
}

func registerPasteTests() {
  check("paste: marks from tags and styles") {
    try html("<p>甲<b>乙</b><strong>丙</strong>丁</p>", "甲**乙丙**丁")
    try html("<p>一<b>词 </b>二 <i> 三</i></p>", "一**词** 二 *三*")
    try html("<p>一<b></b><i> </i>二<u>三</u><s>四</s><del>五</del><mark>六</mark><code>七</code></p>", "一 二三~~四五~~==六==`七`")
    try html("<p>一<span style=\"font-weight: 600\">二</span><span style='font-weight:500'>三</span><span style='font-style:italic'>四</span></p>", "一**二**三*四*")
    try html("<b style=\"font-weight:normal;\"><p>一<span style=\"font-weight:700\">二</span></p></b>", "一**二**")
    try html("<p>一<span style='text-decoration: underline line-through'>二</span>三<span style='text-decoration-line:underline'>四</span></p>", "一~~二~~三~四~")
    // together, one in the other, side by side
    try html("<p><b><i>甲</i></b></p>", "__*甲*__")
    try html("<p>一<b>甲<i>乙</i></b>二</p>", "一__甲*乙*__二")
    try html("<p><i>甲</i><b>乙</b><i>丙</i></p>", "*甲*__乙__*丙*")
    try html("<p>一<b>甲<i>乙</b>丙</i></p>", "一__甲*乙*__丙")
    try html("<p><b>看<a href='https://a.com/x'>这里</a>吧</b></p>", "**看[这里](https://a.com/x)吧**")
    try html("<p><b>a<code>b</code></b></p>", "**a`b`**")
  }
  check("paste: links and pictures") {
    try html("<p><a href='https://a.com/x'><u>甲</u></a> <a href='#top'>乙</a> <a href='javascript:x()' style='text-decoration:underline'>丙</a></p>", "[甲](https://a.com/x) 乙 丙")
    try html("<p>见 <a href='https://zh.wikipedia.org/wiki/A_(b)'>条目</a><sup><a href='https://a.com/#n'>[1]</a></sup></p>", "见 [条目](https://zh.wikipedia.org/wiki/A_%28b%29)[\\[1\\]](https://a.com/#n)")
    try html("<p><b>见</b> <a href='https://a.com/x'>https://a.com/x</a></p>", "**见** https://a.com/x")
    // (only a bare host is the same place with its slash)
    try html("<p><a href='https://a.com/'>https://a.com</a> <a href='https://a.com/x/'>https://a.com/x</a> <b>一</b></p>", "https://a.com [https://a.com/x](https://a.com/x/) **一**")
    try html("<p><b>见</b> <a href='https://a.com/x'>https://a.com/x</a>这里</p>", "**见** <https://a.com/x>这里")
    try html("<p>图：<img src='https://a.com/一 二.png' alt='一只 [猫]'><img src='data:image/png;base64,AAAA' alt='x'><img src='https://a.com/b.png'></p>", "图：[一只 [猫\\]](https://a.com/一%20二.png)[图片](https://a.com/b.png)")
    try html("<p>好<img class='emoji' alt='😀' src='https://a.com/1f600.png'><b>呀</b></p>", "好😀**呀**")
    try html("<p>看!<img src='https://a.com/b.png'></p>", "看\\![图片](https://a.com/b.png)")
  }
  check("paste: blocks") {
    try html("<h1><b>题</b></h1><p>一</p><p>二<br>三</p><hr><h3>小<i>题</i></h3>", "# 题\n\n一\n\n二\n三\n\n---\n\n### 小*题*")
    try html("<ul><li>一<ul><li>二<ol><li>三</li></ol></li></ul></li><li>四</li></ul>", "- 一\n  - 二\n    1. 三\n- 四")
    try html("<ol start=3><li>一</li><li>二<ol start=5><li>甲</li><li>乙</li></ol></li><li>三</li></ol>", "3. 一\n4. 二\n  1. 甲\n  2. 乙\n5. 三")
    try html("<ol start='3'><li>一</li><li value='9'>二</li><li>三</li></ol>", "3. 一\n9. 二\n10. 三")
    try html("<ol start='-5'><li>一</li><li>二</li></ol>", "0. 一\n1. 二")
    try html("<ul><li><input type=checkbox checked> 一</li><li><input type=checkbox> 二</li></ul>", "- [x] 一\n- [ ] 二")
    try html("<ul><li><p>一</p><p>二</p></li><li>三<pre><code class='language-js'>a\n  b</code></pre></li></ul>", "- 一\n  二\n- 三\n  ```js\na\n  b\n  ```")
    try html("<blockquote><p>一</p><p>二</p><ul><li>三</li></ul></blockquote><p>四</p>", "> 一\n>\n> 二\n>\n> - 三\n\n四")
    try html("<blockquote><p>一</p><blockquote><p>二</p></blockquote></blockquote>", "> 一\n>\n> > 二")
    try html("<blockquote><p>一</p><pre>x</pre><p>二</p></blockquote>", "> 一\n\n```\nx\n```\n\n> 二")
    try html("<p>一</p><pre>a ``` b\n\n&lt;i&gt;</pre>", "一\n\n````\na ``` b\n\n<i>\n````")
    // (only the line break right after `<pre>` and the last line's end aren't its own)
    try html("<p>一</p><pre><code>\n\nx\n\n</code></pre><pre>\n\n\ty\tz\n</pre>", "一\n\n```\n\n\nx\n\n```\n\n```\n\n\ty\tz\n```")
    try html("<p>一<p><b>二</b><li>三", "一\n\n**二**\n\n- 三")
  }
  check("paste: white space and characters") {
    try html("<div>\n  <p>一\n   二</p>\n  <p><b>三</b>&nbsp;&nbsp;四&nbsp;</p>\n</div>", "一 二\n\n**三**  四")
    try html("<p>\u{FEFF}一\u{200B}二&shy;三&ZeroWidthSpace; <b>四</b> 👨‍👩‍👧</p>", "一二三 **四** 👨‍👩‍👧")
    try html("<p><b>&lt;&amp;&copy;&#8212;&#x4E2D;&#150;&hellip;&foo; &copy2 &amp;lt;</b></p>", "**<&©—中–…&foo; ©2 &lt;**")
    try html("<p>一<b>二</b><span style='display:none'>藏</span><script>x</script><!-- 注 --><style>p{}</style></p>", "一**二**")
    try html("<p style='white-space:pre-wrap'>一  二\n三 <b>四</b></p>", "一  二\n三 **四**")
    try equal(cleaned("a\r\nb\rc\u{2028}d\u{A0}e\u{200D}f"), "a\nb\nc\nd ef")
  }
  check("paste: highlights") {
    try html("<p>一<span style='background-color: rgb(255, 240, 0)'>二</span><span style='background:#fff'>三</span><span style='background-color:rgba(0,0,0,0)'>四</span></p>", "一==二==三四")
    try html("<p><span style='background-color:#fe0'>一</span><span style='background-color:#fe0'>二<b>三</b></span></p>", "一二**三**")
  }
  check("paste: tables") {
    try html("<table><tr><th>名</th><th style='text-align:right'>数</th></tr><tr><td>a|b</td><td>一<br>二</td></tr><tr><td colspan=2>合</td></tr></table>", "| 名 | 数 |\n| --- | ---: |\n| a\\|b | 一<br>二 |\n| 合 |  |")
    try html("<table><tr><td rowspan=2>甲</td><td>1</td></tr><tr><td>2</td></tr></table>", "| 甲 | 1 |\n| --- | --- |\n|  | 2 |")
    try html("<table><tr><td>只有一格<b>的</b></td></tr></table>", "只有一格**的**")
    try html("<table><tr><td><table><tr><td>甲</td><td>乙</td></tr></table></td><td><p>边上</p></td></tr></table>", "| 甲 | 乙 |\n| --- | --- |\n\n边上")
    try html("<table><tr><td>写 &lt;br&gt; 和 ` 和 \\</td><td><b>一<br>二</b></td></tr><tr><td>&lt;br&gt;</td><td><b>一<br>二</b></td></tr></table>", "| 写 <br\\> 和 \\` 和 \\ | 一<br>二 |\n| --- | --- |\n| <br\\> | **一**<br>**二** |")
  }
  check("paste: letters that would be marks") {
    // (with a bold word, so that it is more than plain text)
    let cases: [(String, String)] = [
      ("**星号**", "\\**星号**"), ("__init__", "\\__init__"), ("2*3*4", "2\\*3*4"), ("_a_", "\\_a_"), ("~~a~~", "\\~~a~~"), ("~a~", "\\~a~"),
      ("a==b==c", "a\\==b==c"), ("用 `a` 写", "用 \\`a` 写"), ("[a](b)", "\\[a](b)"), ("[[a]]", "\\[[a]]"), ("[^1]", "\\[^1]"), ("![a](b)", "!\\[a](b)"),
      ("$x$", "\\$x$"), ("&lt;https://a.com>", "\\<https://a.com>"), (":pm-cat:", "\\:pm-cat:"), ("说 #标签", "说 \\#标签"),
      ("# 一", "\\# 一"), ("- 一", "\\- 一"), ("+ 一", "\\+ 一"), ("* 一", "\\* 一"), ("12. 一", "12\\. 一"), ("3) 一", "3\\) 一"), ("> 一", "\\> 一"), ("---", "\\---"), ("***", "\\***"),
      ("- - -", "\\- - -"), ("```js", "\\```js"), ("~~~", "\\~~~"), ("$$", "\\$$"), ("$$x$$", "\\$\\$x$$"), ("[^1]: 注", "\\[^1]: 注"), ("![[a]]", "!\\[[a]]"),
      ("一 &lt;!-- {\"fold\":true} -->", "一 \\<!-- {\"fold\":true} -->"),
      ("\\*一 \\# \\\\", "\\\\*一 \\\\# \\\\\\"), ("**一\\**", "\\*\\*一\\\\**"),
      // nothing to keep apart
      ("a_b_c 2 * 3 $5 和 $6 C# x < y [注] ~5 1.5 #", "a_b_c 2 * 3 $5 和 $6 C# x < y [注] ~5 1.5 #"), ("| a |", "| a |"), ("https://a.com/a_b_*c*", "https://a.com/a_b_*c*"),
      ("C:\\Users\\文件 \\d+", "C:\\Users\\文件 \\d+"), ("一\\", "一\\"),
    ]
    for (a, b) in cases { try html("<p>\(a)</p><p><b>粗</b></p>", b + "\n\n**粗**") }
    try html("<p><b>a *b* c</b></p>", "**a \\*b* c**")
    try html("<p><b>粗</b><br>| a |<br>|---|</p>", "**粗**\n| a |\n\\|---|")
    try html("<ul><li>[ ] 一</li><li># 二</li><li>- 三</li></ul>", "- \\[ ] 一\n- # 二\n- - 三")
    try html("<blockquote><p>[!NOTE]</p><p>&gt; 一</p></blockquote>", "> \\[!NOTE]\n>\n> \\> 一")
  }
  check("paste: formulas") {
    let katex = { (tex: String, display: Bool) in "\(display ? "<span class=\"katex-display\">" : "")<span class=\"katex\"><span class=\"katex-mathml\"><math xmlns=\"http://www.w3.org/1998/Math/MathML\"><semantics><mrow><mi>E</mi><mspace/><mo>=</mo></mrow><annotation encoding=\"application/x-tex\">\(tex)</annotation></semantics></math></span><span class=\"katex-html\" aria-hidden=\"true\"><span class=\"mord\">E</span></span></span>\(display ? "</span>" : "")" }
    try html("<p>质能 \(katex("E=mc^2", false))，对。</p>\(katex("\\sum_{i}\n x_i", true))<p>完</p>", "质能 $E=mc^2$，对。\n\n$$\n\\sum_{i}\n x_i\n$$\n\n完")
    try html("<p>见<span class=\"mwe-math-element\"><span class=\"mwe-math-mathml-inline\" style=\"display: none;\"><math alttext=\"x\"><semantics><mi>x</mi><annotation encoding=\"application/x-tex\">x_1</annotation></semantics></math></span><img src=\"https://wikimedia.org/x.svg\" alt=\"x\"></span></p>", "见$x_1$")
    try html("<p>甲<mjx-container class=\"MathJax\" jax=\"CHTML\" display=\"true\"><mjx-math><mjx-c></mjx-c></mjx-math><mjx-assistive-mml><math display=\"block\"><semantics><mi>y</mi><annotation encoding=\"application/x-tex\">y</annotation></semantics></math></mjx-assistive-mml></mjx-container></p>", "甲\n\n$$y$$")
  }
  registerSourceTests()
  registerPasteboardTests()
  registerRandomPasteTests()
}

// MARK: - where one copies from

private func registerSourceTests() {
  check("paste from: Chrome, Safari") {
    let style = "caret-color: rgb(0, 0, 0); color: rgb(36, 41, 47); font-family: -apple-system, &quot;system-ui&quot;; font-size: 16px; font-style: normal; font-variant-caps: normal; font-weight: 400; letter-spacing: normal; orphans: 2; text-align: start; text-indent: 0px; text-transform: none; white-space: normal; background-color: rgb(255, 255, 255); text-decoration: none;"
    try html("<meta charset='utf-8'><span style=\"\(style)\">柚子是一种</span><a href=\"https://example.com/fruit\" title=\"水果\" style=\"\(style) text-decoration: underline;\">水果</a><span style=\"\(style)\">，<span class=\"Apple-converted-space\">&nbsp;</span></span><strong style=\"\(style) font-weight: 600;\">很甜</strong><span style=\"\(style)\">。</span>", "柚子是一种[水果](https://example.com/fruit)， **很甜**。")
    try html("<meta charset='utf-8'><h2 style=\"\(style) font-weight: 600;\">怎么挑</h2><p style=\"\(style)\">看皮。</p><ul style=\"\(style)\"><li style=\"margin: 0\">重的</li><li>皮薄的</li></ul>", "## 怎么挑\n\n看皮。\n\n- 重的\n- 皮薄的")
    // words only: as the plain text
    try html("<meta charset='utf-8'><span style=\"\(style)\">只有字 **这样**</span>", nil)
    try html("<p style=\"\(style)\">一</p><p style=\"\(style)\">二</p>", nil)
  }
  check("paste from: Google Docs") {
    try html("<meta charset='utf-8'><meta charset=\"utf-8\"><b style=\"font-weight:normal;\" id=\"docs-internal-guid-1\"><h1 dir=\"ltr\" style=\"line-height:1.38;margin-top:20pt;\"><span style=\"font-size:20pt;font-family:Arial,sans-serif;color:#000000;background-color:transparent;font-weight:400;font-style:normal;text-decoration:none;white-space:pre;white-space:pre-wrap;\">计划</span></h1><p dir=\"ltr\"><span style=\"font-weight:400;white-space:pre-wrap;\">先 </span><span style=\"font-weight:700;white-space:pre-wrap;\">想清楚 </span><span style=\"font-weight:400;font-style:italic;background-color:#ffff00\">再动手</span></p><br /><ul style=\"margin-top:0\"><li dir=\"ltr\" style=\"list-style-type:disc\" aria-level=\"1\"><p dir=\"ltr\" role=\"presentation\"><span style=\"font-weight:400\">一</span></p></li><ul><li dir=\"ltr\" aria-level=\"2\"><p dir=\"ltr\" role=\"presentation\"><span>一之一</span></p></li></ul><li aria-level=\"1\"><p role=\"presentation\"><span>二</span></p></li></ul><br><div dir=\"ltr\" align=\"left\"><table style=\"border:none\"><colgroup><col width=\"100\"><col></colgroup><tbody><tr><td><p dir=\"ltr\"><span style=\"font-weight:700\">谁</span></p></td><td><p><span>事</span></p></td></tr><tr><td><p><span>甲</span></p></td><td><p><span>写</span></p><p><span>改</span></p></td></tr></tbody></table></div></b>",
      "# 计划\n\n先 **想清楚** ==*再动手*==\n\n- 一\n  - 一之一\n- 二\n\n| 谁 | 事 |\n| --- | --- |\n| 甲 | 写<br>改 |")
  }
  check("paste from: Word, WPS") {
    try html("<html xmlns:o=\"urn:schemas-microsoft-com:office:office\" xmlns:w=\"urn:schemas-microsoft-com:office:word\"><head><meta name=Generator content=\"Microsoft Word 15\"><style><!-- p.MsoNormal {margin:0cm;} --></style></head><body lang=ZH-CN style='tab-interval:21.0pt'><!--StartFragment--><h1>总<span lang=EN-US>结<o:p></o:p></span></h1><p class=MsoNormal><b><span style='font-family:宋体'>要点</span></b><span lang=EN-US>:<o:p></o:p></span></p><p class=MsoNormal><span lang=EN-US><o:p>&nbsp;</o:p></span></p><p class=MsoListParagraph style='margin-left:22.0pt;text-indent:-22.0pt;mso-list:l0 level1 lfo1'><![if !supportLists]><span lang=EN-US><span style='mso-list:Ignore'>1.<span style='font:7.0pt \"Times New Roman\"'>&nbsp;&nbsp;&nbsp; </span></span></span><![endif]>第一<span lang=EN-US><o:p></o:p></span></p><p class=MsoListParagraph style='mso-list:l0 level2 lfo1'><![if !supportLists]><span style='font-family:Wingdings'><span style='mso-list:Ignore'>l<span>&nbsp;</span></span></span><![endif]>里面\n的</p><p class=MsoListParagraph style='mso-list:l0 level1 lfo1'><span style='mso-list:Ignore'>2.<span>&nbsp;</span></span>第二</p><table class=MsoTableGrid border=1><tr style='mso-yfti-irow:0'><td width=277 valign=top><p class=MsoNormal align=center style='text-align:center'><b>甲<o:p></o:p></b></p></td><td><p class=MsoNormal>乙<o:p></o:p></p></td></tr><tr><td><p class=MsoNormal>1</p></td><td><p class=MsoNormal><u>2</u></p></td></tr></table><!--EndFragment--></body></html>",
      "# 总结\n\n**要点**:\n\n1. 第一\n  - 里面 的\n2. 第二\n\n| 甲 | 乙 |\n| --- | --- |\n| 1 | ~2~ |")
    try html("<html><body><!--StartFragment--><p class=MsoNormal style=\"margin-left:21.0000pt;mso-list:l0 level1 lfo1;\" ><![if !supportLists]><span style=\"font-family:Wingdings;\" ><span style='mso-list:Ignore;' >·<span>&nbsp;</span></span></span><![endif]><b><span style=\"font-weight:bold;\" ><font face=\"宋体\" >粗</font></span></b><span ><font>细</font></span><span ><o:p></o:p></span></p><!--EndFragment--></body></html>", "- **粗**细")
  }
  check("paste from: Excel") {
    try html("<html xmlns:x=\"urn:schemas-microsoft-com:office:excel\"><head><style>.xl65 {font-weight:700;}</style></head><body link=\"#0563C1\"><table border=0 cellpadding=0 cellspacing=0 width=174 style='border-collapse:collapse;width:130pt'><!--StartFragment--><col width=87 span=2 style='width:65pt'><tr height=21><td height=21 class=xl65 width=87>项目</td><td class=xl65 style='border-left:none'>金额</td></tr><tr height=21><td>房租</td><td align=right style='text-align:right'>3,000.00</td></tr><tr><td>水电</td><td align=right>210</td></tr><!--EndFragment--></table></body></html>", "| 项目 | 金额 |\n| --- | ---: |\n| 房租 | 3,000.00 |\n| 水电 | 210 |")
  }
  check("paste from: 备忘录") {
    try html("<html><head><meta http-equiv=\"Content-Type\" content=\"text/html; charset=UTF-8\"><title></title><meta name=\"Generator\" content=\"Cocoa HTML Writer\"><style type=\"text/css\">p.p1 {margin: 0.0px} span.s1 {font: 13px}</style></head><body><p class=\"p1\"><span class=\"s1\"><b>购物</b></span></p><p class=\"p2\"><span class=\"s2\"></span><br></p><ul class=\"ul1\"><li class=\"li3\"><span class=\"s3\"></span><span class=\"s2\">牛奶</span></li><li class=\"li3\"><span class=\"s2\"><i>鸡蛋</i></span></li></ul></body></html>", "**购物**\n\n- 牛奶\n- *鸡蛋*")
  }
  check("paste from: 飞书") {
    try html("<meta charset='utf-8'><div data-page-id=\"doc1\" data-lark-html-role=\"root\" data-docx-has-block-data=\"false\"><h2 class=\"heading-2 ace-line old-record-id-1\">安排</h2><div class=\"ace-line ace-line old-record-id-2\"><strong>周一</strong>开会</div><ul class=\"list-bullet1\"><li class=\"ace-line ace-line old-record-id-3\" data-list=\"bullet\"><div>写稿</div></li></ul><ul class=\"list-check1\"><li class=\"ace-line\" data-list=\"check\"><div>改稿</div></li><li class=\"ace-line\" data-list=\"done\"><div>选题</div></li></ul><pre class=\"ace-line ace-line old-record-id-4\"><code class=\"language-Python\" data-lark-language=\"Python\" data-wrap=\"false\"><div>def f():</div><div>    return 1</div></code></pre></div>",
      "## 安排\n\n**周一**开会\n\n- 写稿\n\n- [ ] 改稿\n- [x] 选题\n\n```python\ndef f():\n    return 1\n```")
  }
  check("paste from: ChatGPT") {
    try html("<meta charset='utf-8'><p data-start=\"0\" data-end=\"9\">可以这样写：</p><pre class=\"overflow-visible!\" data-start=\"10\"><div class=\"contain-inline-size rounded-2xl relative bg-token-sidebar-surface-primary\"><div class=\"flex items-center text-token-text-secondary\">python</div><div class=\"sticky top-9\"><button class=\"flex gap-1\">复制代码</button></div><div class=\"overflow-y-auto p-4\" dir=\"ltr\"><code class=\"whitespace-pre! language-python\"><span><span class=\"hljs-keyword\">for</span></span><span> x </span><span class=\"hljs-keyword\">in</span><span> xs:\n    </span><span class=\"hljs-built_in\">print</span><span>(x)\n</span></code></div></div></pre><ol data-start=\"1\"><li><p><strong>第一步</strong>：跑 <code data-start=\"3\">main.py</code></p></li><li><p>第二步</p></li></ol><hr>",
      "可以这样写：\n\n```python\nfor x in xs:\n    print(x)\n```\n\n1. **第一步**：跑 `main.py`\n2. 第二步\n\n---")
  }
  check("paste from: GitHub") {
    try html("<meta charset='utf-8'><div class=\"markdown-heading\" dir=\"auto\"><h2 class=\"heading-element\" dir=\"auto\">Install</h2><a id=\"user-content-install\" class=\"anchor\" aria-label=\"Permalink: Install\" href=\"#install\"><svg class=\"octicon octicon-link\"><path d=\"m7\"></path></svg></a></div><div class=\"highlight highlight-source-shell notranslate position-relative\"><pre>npm install <span class=\"pl-k\">--save</span>\nnpm test</pre><div class=\"zeroclipboard-container\"><clipboard-copy value=\"x\">Copy</clipboard-copy></div></div><ul class=\"contains-task-list\"><li class=\"task-list-item\"><input type=\"checkbox\" class=\"task-list-item-checkbox\" checked=\"\" disabled=\"\"> done</li><li class=\"task-list-item\"><input type=\"checkbox\" disabled=\"\"> <em>todo</em></li></ul><markdown-accessiblity-table><table><thead><tr><th align=\"left\">a</th><th align=\"center\">b</th></tr></thead><tbody><tr><td align=\"left\"><code>x|y</code></td><td align=\"center\">2</td></tr></tbody></table></markdown-accessiblity-table>",
      "## Install\n\n```shell\nnpm install --save\nnpm test\n```\n\n- [x] done\n- [ ] *todo*\n\n| a | b |\n| :--- | :---: |\n| `x\\|y` | 2 |")
  }
  check("paste from: 微信公众号") {
    try html("<section style=\"margin: 0 8px;line-height: 1.75em;\"><span leaf=\"\" style=\"font-size: 15px;\">　　柚子的<strong style=\"color: rgb(255, 104, 39);\"><span leaf=\"\">第一课</span></strong></span></section><p style=\"text-align: center;\"><img class=\"rich_pages wxw-img\" data-src=\"https://mmbiz.qpic.cn/a/640?wx_fmt=png\" src=\"data:image/svg+xml,x\" data-ratio=\"0.5\"></p><section class=\"code-snippet__fix code-snippet__js\"><ul class=\"code-snippet__line-index\"><li></li><li></li></ul><pre class=\"code-snippet__js\" data-lang=\"javascript\"><code><span leaf=\"\"><span class=\"code-snippet__keyword\">let</span> a = 1</span></code><code><span leaf=\"\">b()</span></code></pre></section><section><span leaf=\"\"><br></span></section><section><span leaf=\"\">完。</span></section>",
      "柚子的**第一课**\n\n[图片](https://mmbiz.qpic.cn/a/640?wx_fmt=png)\n\n```javascript\nlet a = 1\nb()\n```\n\n完。")
  }
  check("paste from: an editor") {
    try html("<meta charset='utf-8'><div style=\"color: #d4d4d4;background-color: #1e1e1e;font-family: Menlo, Monaco, 'Courier New', monospace;font-weight: normal;font-size: 12px;line-height: 18px;white-space: pre;\"><div><span style=\"color: #569cd6;font-weight: bold\">const</span><span style=\"color: #d4d4d4;\"> a = 1</span></div><br><div>b()</div></div>", nil)
    try html("<html><head><meta http-equiv=\"content-type\"></head><body><pre style=\"background-color:#2b2b2b;color:#a9b7c6;font-family:'JetBrains Mono',monospace;\"><span style=\"color:#cc7832;\">fun </span>main()</pre></body></html>", nil)
  }
}

// MARK: - the pasteboard

private func registerPasteboardTests() {
  check("paste: which of what is on the clipboard") {
    func got(_ plain: Bool = false, _ fill: (NSPasteboard) -> Void) -> Pasted? {
      let b = board(fill)
      defer { b.releaseGlobally() }
      return pasted(from: b, plain: plain)
    }
    let png = NSPasteboard.PasteboardType("public.png")
    try equal(got { _ in }, nil)
    try equal(got { $0.setString("一\r\n二\u{200B}", forType: .string) }, .text("一\n二"))
    try equal(got { $0.setString("<p>一<b>二</b></p>", forType: .html); $0.setString("一二", forType: .string) }, .text("一**二**"))
    try equal(got(true) { $0.setString("<p>一<b>二</b></p>", forType: .html); $0.setString("一二", forType: .string) }, .text("一二"))
    try equal(got { $0.setString("<p><span>**一**</span></p>", forType: .html); $0.setString("**一**", forType: .string) }, .text("**一**"))
    try equal(got { $0.setString("<pre>a  b</pre>", forType: .html); $0.setString("a  b", forType: .string) }, .text("a  b"))
    try equal(got { $0.setString("<div>一</div>", forType: .html) }, .text("一"))
    try equal(got { $0.setData(Data([1, 2]), forType: png) }, .image(Data([1, 2]), png))
    // 「拷贝图像」; a page with a picture in it; a sheet's cells with a picture of them
    try equal(got { $0.setString("<img src='https://a.com/a.png'>", forType: .html); $0.setData(Data([1]), forType: png) }, .image(Data([1]), png))
    try equal(got { $0.setString("<p>一<img src='https://a.com/a.png'></p>", forType: .html); $0.setData(Data([1]), forType: png) }, .text("一[图片](https://a.com/a.png)"))
    try equal(got { $0.setString("甲\t乙", forType: .string); $0.setData(Data([1]), forType: png) }, .text("甲\t乙"))
    let file = URL(fileURLWithPath: "/usr/share/dict/words")
    try equal(got { $0.writeObjects([file as NSURL]) }, .files([file]))
    let rtf = NSMutableAttributedString(string: "一二", attributes: [.font: NSFont(name: "Helvetica", size: 12)!])
    rtf.addAttribute(.font, value: NSFont(name: "Helvetica-Bold", size: 12)!, range: NSRange(location: 1, length: 1))
    let data = rtf.rtf(from: NSRange(location: 0, length: 2))!
    try equal(got { $0.setData(data, forType: .rtf); $0.setString("一二", forType: .string) }, .text("一**二**"))
  }
  check("paste: RTF") {
    let plain = NSFont(name: "Helvetica", size: 12)!, bold = NSFont(name: "Helvetica-Bold", size: 12)!, mono = NSFont(name: "Menlo-Regular", size: 12)!
    let all = NSMutableAttributedString()
    func add(_ s: String, _ a: [NSAttributedString.Key: Any] = [:]) { all.append(NSAttributedString(string: s, attributes: [.font: plain].merging(a) { $1 })) }
    func style(_ change: (NSMutableParagraphStyle) -> Void) -> NSParagraphStyle { let p = NSMutableParagraphStyle(); change(p); return p }
    add("大题\n", [.font: bold, .paragraphStyle: style { $0.headerLevel = 2 }])
    add("看 "); add("这里 ", [.link: URL(string: "https://a.com/x")!, .underlineStyle: 1]); add("和 "); add("f(x)", [.font: mono]); add("、"); add("删", [.strikethroughStyle: 1]); add("\u{2028}*一*\n")
    add("\n")
    let dots = NSTextList(markerFormat: .disc, options: 0), numbers = NSTextList(markerFormat: .decimal, options: 0)
    add("\t•\t甲\n", [.paragraphStyle: style { $0.textLists = [dots] }])
    add("\t1.\t", [.paragraphStyle: style { $0.textLists = [dots, numbers] }]); add("乙\n", [.font: bold, .paragraphStyle: style { $0.textLists = [dots, numbers] }])
    let table = NSTextTable()
    table.numberOfColumns = 2
    for (r, c, s) in [(0, 0, "名"), (0, 1, "数"), (1, 0, "a|b"), (1, 1, "1\n2")] {
      add(s + "\n", [.font: r == 0 ? bold : plain, .paragraphStyle: style { $0.textBlocks = [NSTextTableBlock(table: table, startingRow: r, rowSpan: 1, startingColumn: c, columnSpan: 1)] }])
    }
    add("完")
    let want = "## 大题\n\n看 [这里](https://a.com/x) 和 `f(x)`、~~删~~\n\\*一*\n\n- 甲\n  1. **乙**\n\n| 名 | 数 |\n| --- | --- |\n| a\\|b | 1<br>2 |\n\n完"
    try equal(markdown(from: all), want)
    try equal(markdown(from: NSAttributedString(string: "let a = 1\nb()", attributes: [.font: mono])), nil)
    try equal(markdown(from: NSAttributedString(string: "一\n二", attributes: [.font: plain])), nil)
  }
  check("paste: into a cell, code, an address over words") {
    try equal(cellPaste("一\n\n**二** | 三"), "一<br>**二** \\| 三")
    try equal(cellPaste("# 题\n\n- 甲\n- 乙\n\n> 引\n\n```js\na | b\n```\n\n| x | y |\n| - | - |\n| 1 | 2 |\n\n$$\nx\n$$"), "题<br>- 甲<br>- 乙<br>引<br>`a \\| b`<br>x y<br>1 2<br>$x$")
    try equal(pasteText(.text("a\nb\r\nc"), into: .inlineCode), "a b c")
    try equal(pasteText(.text("a\r\n**b**"), into: .code), "a\n**b**")
    try equal(pasteText(.text("**b**\n|"), into: .body), "**b**\n|")
    try equal(pasteText(.files([]), into: .body), "")
    try expect(PasteInto.code.plain && PasteInto.formula.plain && PasteInto.inlineCode.plain && !PasteInto.cell.plain, "plain")
    try equal(linked(" https://a.com/a_(b)\n", over: "字"), "[字](https://a.com/a_%28b%29)")
    try equal(linked("www.a.com", over: " 两 词 "), " [两 词](https://www.a.com) ")
    try equal(linked("mailto:a@b.c", over: "**信**"), "[**信**](mailto:a@b.c)")
    for (u, w) in [("不是", "字"), ("https://a.com 后面", "字"), ("https://a.com", ""), ("https://a.com", "一\n二"), ("https://a.com", "[1]"), ("https://a.com", "https://b.com"), ("javascript:x", "字"), ("https://", "字")] {
      try equal(linked(u, over: w), nil, "\(u) over \(w)")
    }
  }
  check("copy: letters made plain") {
    let s = "\\*一\\* **二\\*三**", p = ParsedText(s)
    func got(_ a: Int, _ b: Int) -> String { copied(NSRange(location: a, length: b - a), p) }
    try equal(got(1, 5), "\\*一\\*")
    try equal(got(1, 2), "*")
    try equal(got(1, 4), "\\*一")
    try equal(got(2, 5), "一\\*")
    try equal(got(5, 11), " **二\\***")
    try equal(got(10, 14), "**\\*三**")
  }
  check("paste: a page of anything is read") {
    var g = Seeded(71)
    let bits = ["<", ">", "<b", "</b>", "<p>", "</p>", "<li>", "<ul>", "</ul>", "<table>", "<tr>", "<td>", "</td>", "</table>", "&", "&#", "&#x", "&amp", ";", "\"", "'", "=", " ", "一", "a", "<!--", "-->", "<!", "<pre>", "<code>", "</pre>", "style='", "<h2>", "<a href=", "https://a.com", "<img src=", "*", "`", "|", "\n", "<script>", "</script>", "<blockquote>", "\u{200D}", "😀"]
    for _ in 0..<1500 {
      let s = (0..<Int.random(in: 1...40, using: &g)).map { _ in bits.randomElement(using: &g)! }.joined()
      _ = markdown(fromHTML: s)
    }
    _ = markdown(fromHTML: String(repeating: "<div><b>", count: 50_000) + "一")
    _ = markdown(fromHTML: String(repeating: "<ul><li>", count: 3_000) + "一")
  }
}

// MARK: - random rich text

private func registerRandomPasteTests() {
  check("paste: random rich text reads the same") {
    var g = Seeded(20261223)
    let words = ["柚子", "甲乙丙", "a", "Bear", "2.5", "，", "。", " ", "  ", "😀", "👨‍👩‍👧", "é", "*", "**", "_", "__", "~", "~~", "==", "`", "``", "[", "]", "[[", "]]", "(", ")", "](", "$", "$$", "#", "# ", "- ", "1. ", "> ", "|", "\\", "<br>", "<", ">", "!", "https://a.com/b", ":pm-cat:", "---", "[x] ", "🟢", "```", "<!-- {\"fold\":true} -->"]
    let tags: [(Look, String, String)] = [(.bold, "<b>", "</b>"), (.italic, "<em>", "</em>"), (.underline, "<u>", "</u>"), (.strike, "<s>", "</s>"), (.highlight, "<mark>", "</mark>"), (.code, "<code>", "</code>"), (.link, "<a href=\"https://a.com/x\">", "</a>")]
    var exact = (0, 0), all = (0, 0), gone = 0
    for round in 0..<(ProcessInfo.processInfo.environment["MANY_PASTES"] == nil ? 3000 : 60000) {
      let literal = round % 2 == 1
      var units: [unichar] = [], look: [Look] = [], body = ""
      let kind = Int.random(in: 0..<4, using: &g) // a paragraph, an item, a quote, a cell
      for _ in 0..<Int.random(in: 1...7, using: &g) {
        let w = literal ? words.randomElement(using: &g)! : words[Int.random(in: 0..<12, using: &g)]
        var l: Look = []
        for t in tags where Int.random(in: 0..<5, using: &g) == 0 { l.insert(t.0) }
        units += Array(w.utf16)
        look += w.utf16.map { _ in l }
        let esc = w.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;").replacingOccurrences(of: " ", with: "&nbsp;")
        let mine = tags.filter { l.contains($0.0) }
        body += mine.map(\.1).joined() + esc + mine.reversed().map(\.2).joined()
      }
      let page = "<p><b>头</b></p>" + ["<p>\(body)</p>", "<ul><li>\(body)</li></ul>", "<blockquote><p>\(body)</p></blockquote>", "<table><tr><td>一</td><td>二</td></tr><tr><td>\(body)</td><td>尾</td></tr></table>"][kind]
      guard let md = markdown(fromHTML: page) else { throw Failure(what: "nothing for \(page)") }
      // what it should read: no spaces at the ends, marks around no space, no underline in a link or under a line through
      let a = units.firstIndex { !isJSSpace($0) } ?? units.count, b = (units.lastIndex { !isJSSpace($0) } ?? units.count - 1) + 1
      if a >= b { continue }
      let p = ParsedText(md), seen = Seen(p)
      let parts = seen.parts.filter { if case .address = $0.site { return false }; return true }
      let part = kind == 3 ? parts[parts.count - 2] : parts.last!
      let got = Array(part.units)
      try equal(String(decoding: got.map { seen.units[$0] }, as: UTF16.self), String(decoding: units[a..<b], as: UTF16.self), "\(page)\n\(md)")
      try expect(parts.count == (kind == 3 ? 5 : 2), "more lines or cells: \(md)")
      // never so: a look nobody gave a letter
      var clean = true, lost = false
      for (k, i) in got.enumerated() where !isJSSpace(units[a + k]) {
        var want = look[a + k]
        let c = units[a + k]
        if !want.isDisjoint(with: [.link, .strike]) { want.remove(.underline) }
        if c == 0x5D, want.contains(.code) { want.remove(.link) }
        let had = seen.look[i].subtracting([.url, .autolink])
        if had == want { continue }
        clean = false
        if !want.isSubset(of: had) { lost = true }
        let more = had.subtracting(want)
        try expect(more.isEmpty, "\(String(UnicodeScalar(c) ?? "?")) is \(had.rawValue), not \(want.rawValue)\n\(page)\n\(md)")
      }
      if literal { all.1 += 1 } else { all.0 += 1 }
      if literal { if clean { exact.1 += 1 } } else if clean { exact.0 += 1 }
      if lost, !literal {
        // (an underline touching a strikethrough can't be written)
        let touch = (a..<(b - 1)).contains { (look[$0].contains(.underline) && look[$0 + 1].contains(.strike)) || (look[$0 + 1].contains(.underline) && look[$0].contains(.strike)) }
        if !touch { gone += 1 }
      }
    }
    try expect(gone * 500 < all.0, "\(gone) of \(all.0) lost a mark that touches no other of its kind")
    print("random rich text: \(exact.0) of \(all.0) exact without letters that could be marks, \(exact.1) of \(all.1) with")
  }
}
