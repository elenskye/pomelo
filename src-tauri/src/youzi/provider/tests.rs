use super::*;
use std::io::{Read, Write};
use std::net::TcpListener;

fn parse_all(flavor: Flavor, chunks: &[&[u8]]) -> (Vec<Event>, Result<(), String>) {
    let mut p = Parser::new(flavor);
    let mut out = vec![];
    for c in chunks {
        match p.push(c) {
            Ok(e) => out.extend(e),
            Err(e) => return (out, Err(e)),
        }
    }
    match p.finish() {
        Ok(e) => out.extend(e),
        Err(e) => return (out, Err(e)),
    }
    (out, p.verdict())
}

#[test]
fn stream_with_reasoning_usage_and_split_utf8() {
    let body = "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"想\"}}]}\r\n\r\n: comment\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":2}}\n\ndata: [DONE]\n\n";
    let bytes = body.as_bytes();
    // split inside the 3-byte "你"
    let cut = body.find("你").unwrap() + 1;
    let (events, ok) = parse_all(Flavor::Cloud, &[&bytes[..cut], &bytes[cut..]]);
    ok.unwrap();
    assert_eq!(
        events,
        [Event::Reasoning("想".into()), Event::Content("你好".into()), Event::Finished("stop".into()), Event::Usage { prompt: 5, completion: 2, cached: 0, written: 0 }]
    );
}

#[test]
fn multiline_data_and_missing_trailing_blank_line() {
    let (e, ok) = parse_all(Flavor::Cloud, &[b"data: {\"choices\":\ndata: [{\"delta\":{\"content\":\"a\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]"]);
    ok.unwrap();
    assert_eq!(e, [Event::Content("a".into()), Event::Finished("stop".into())]);
}

#[test]
fn cut_streams_and_errors() {
    let (_, ok) = parse_all(Flavor::Cloud, &[b"data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n\n"]);
    assert_eq!(ok.unwrap_err(), failure::INTERRUPTED);
    // server error text is never shown
    let (_, ok) = parse_all(Flavor::Cloud, &[b"data: {\"error\":{\"message\":\"secret detail\"}}\n\n"]);
    assert_eq!(ok.unwrap_err(), failure::UNAVAILABLE);
    // OpenRouter passes the upstream status on: a burst limit reads as one, and is asked again
    let (_, ok) = parse_all(Flavor::Cloud, &[b"data: {\"choices\":[],\"error\":{\"code\":429,\"message\":\"Provider returned error\"}}\n\n"]);
    assert_eq!(ok.unwrap_err(), failure::LIMITED);
    let (_, ok) = parse_all(Flavor::Cloud, &[b"data: {\"choices\":[],\"error\":{\"code\":502,\"message\":\"Upstream error from Alibaba: <400> InternalError.Algo.DataInspectionFailed: Output data may contain inappropriate content.\"}}\n\n"]);
    assert_eq!(ok.unwrap_err(), failure::INSPECTED);
    let (_, ok) = parse_all(Flavor::Cloud, &[b"data: {\"choices\":[],\"error\":{\"code\":502,\"message\":\"Upstream error from Alibaba: Output data may contain inappropriate content.\",\"metadata\":{\"error_type\":\"provider_unavailable\"}}}\n\n"]);
    assert_eq!(ok.unwrap_err(), failure::INSPECTED);
    assert!(transient(failure::LIMITED) && transient(failure::UNAVAILABLE) && transient(failure::NETWORK) && !transient(failure::REQUEST) && !transient(failure::UNAUTHORIZED));
    assert_eq!((backoff(0, None), backoff(5, None), backoff(0, Some(60)), backoff(1, Some(3))), (Duration::from_secs(2), Duration::from_secs(10), Duration::from_secs(20), Duration::from_secs(3)));
    // cloud needs a finish reason before [DONE]
    let (_, ok) = parse_all(Flavor::Cloud, &[b"data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}]}\n\ndata: [DONE]\n\n"]);
    assert_eq!(ok.unwrap_err(), failure::INTERRUPTED);
    let (_, ok) = parse_all(Flavor::Cloud, &[b"data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"weird\"}]}\n\n"]);
    assert_eq!(ok.unwrap_err(), failure::RESPONSE);
    let big = vec![b'x'; FRAME_LIMIT + 1];
    let (_, ok) = parse_all(Flavor::Cloud, &[&big]);
    assert_eq!(ok.unwrap_err(), failure::TOO_LARGE);
}

#[test]
fn cloud_reasoning_field_and_other_choices() {
    let (e, ok) = parse_all(
        Flavor::Cloud,
        &[b"data: {\"choices\":[{\"index\":0,\"delta\":{\"reasoning\":\"r\",\"content\":\"c\"}},{\"index\":1,\"delta\":{\"content\":\"x\"}}]}\n\ndata: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"length\"}],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":4}}\n\ndata: [DONE]\n\n"],
    );
    ok.unwrap();
    assert_eq!(e, [Event::Reasoning("r".into()), Event::Content("c".into()), Event::Finished("length".into()), Event::Usage { prompt: 3, completion: 4, cached: 0, written: 0 }]);
}

#[test]
fn request_bodies_per_service() {
    let msgs = [Msg::new("user", "hi")];
    let model = |service| CloudModel { id: "x".into(), name: "X".into(), api_model: "api-x".into(), service, context_window: 131_072, max_output_tokens: 8192, thinking: Think::Switch, efforts: vec![], default_effort: None, price: None, profile: String::new() };
    let oa = body(&Target::Cloud { model: model(Service::OpenAi), key: "k".into() }, &msgs, &Options { max_tokens: Some(99_999), thinking: None, ..Default::default() });
    assert_eq!((oa["max_completion_tokens"].as_i64(), oa["store"].as_bool(), oa.get("max_tokens")), (Some(8192), Some(false), None));
    let ds = body(&Target::Cloud { model: model(Service::DeepSeek), key: "k".into() }, &msgs, &Options { max_tokens: None, thinking: Some(true), ..Default::default() });
    assert_eq!((ds["max_tokens"].as_i64(), ds["thinking"]["type"].as_str()), (Some(8192), Some("enabled")));
    let meta = body(&Target::Cloud { model: model(Service::Meta), key: "k".into() }, &msgs, &Options { max_tokens: None, thinking: Some(false), ..Default::default() });
    assert_eq!((meta["max_completion_tokens"].as_i64(), meta.get("reasoning_effort"), meta.get("thinking")), (Some(8192), None, None)); // never "none"
    assert!(!oa.to_string().contains("\"k\"")); // the key is never in the body
}

#[test]
fn tool_calls_written_as_text_run_as_calls() {
    // DeepSeek's markup in the content, split anywhere (here inside the opening mark and a full-width bar)
    let text = "抱歉，重新查：<|open|>tools<|sep|><|open|>call tool=\"pomelo_finance\" index=\"1\"<|sep|><|open|>argument key=\"view\" type=\"string\"<|sep|>entries<|close|>argument<|sep|><|open|>argument key=\"limit\" type=\"number\"<|sep|>5<|close|>argument<|sep|><|close|>call<|sep|><｜open｜>call tool=\"pomelo_search\" index=\"2\"<｜sep｜><｜open｜>argument key=\"query\" type=\"string\"<｜sep｜>The Last of Us 通关<｜close｜>argument<｜sep｜><｜close｜>call<｜sep｜><|close|>tools<|sep|><|close|>message<|sep|>";
    let cut = [text.find("<|op").unwrap() + 3, text.find("｜open｜>call").unwrap() + 3];
    let piece = |t: &str| format!("data: {}\n\n", json!({ "choices": [{ "index": 0, "delta": { "content": t } }] }));
    let body = [piece(&text[..cut[0]]), piece(&text[cut[0]..cut[1]]), piece(&text[cut[1]..]), "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".into()];
    let (e, ok) = parse_all(Flavor::Cloud, &body.iter().map(|b| b.as_bytes()).collect::<Vec<_>>());
    assert!(ok.is_ok());
    let shown: String = e.iter().filter_map(|x| if let Event::Content(t) = x { Some(t.as_str()) } else { None }).collect();
    assert_eq!(shown, "抱歉，重新查：");
    let calls = vec![
        ToolCall { id: "txtcall01".into(), name: "pomelo_finance".into(), arguments: r#"{"limit":5,"view":"entries"}"#.into() },
        ToolCall { id: "txtcall02".into(), name: "pomelo_search".into(), arguments: r#"{"query":"The Last of Us 通关"}"#.into() },
    ];
    assert_eq!(e[e.len() - 2..], [Event::ToolCalls(calls), Event::Finished("tool_calls".into())]);

    // the DSML markup (V4.1), split inside the opening tag's bars
    let text = "\n\n<｜｜DSML｜｜ calls>\n<｜｜DSML｜｜ invoke name=\"pomelo_notes\">\n<｜｜DSML｜｜ parameter name=\"view\" string=\"true\">recent</｜｜DSML｜｜ parameter>\n<｜｜DSML｜｜ parameter name=\"limit\" string=\"false\">5</｜｜DSML｜｜ parameter>\n</｜｜DSML｜｜ invoke>\n<|DSML| invoke name=\"pomelo_todo\">\n</|DSML| invoke>\n</｜｜DSML｜｜ calls>";
    let cut = text.find("DSML").unwrap() - 3;
    let (e, ok) = parse_all(Flavor::Cloud, &[piece(&text[..cut]).as_bytes(), piece(&text[cut..]).as_bytes(), b"data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n"]);
    assert!(ok.is_ok());
    let shown: String = e.iter().filter_map(|x| if let Event::Content(t) = x { Some(t.as_str()) } else { None }).collect();
    assert_eq!(shown, "\n\n");
    let calls = vec![
        ToolCall { id: "txtcall01".into(), name: "pomelo_notes".into(), arguments: r#"{"limit":5,"view":"recent"}"#.into() },
        ToolCall { id: "txtcall02".into(), name: "pomelo_todo".into(), arguments: "{}".into() },
    ];
    assert_eq!(e[e.len() - 2..], [Event::ToolCalls(calls), Event::Finished("tool_calls".into())]);

    // what doesn't parse shows as it came; a lone "<" at a piece's end is only held until the next one
    let odd = "看 <|open|>tools<|sep|>什么也没有";
    let (e, _) = parse_all(Flavor::Cloud, &[piece("a <").as_bytes(), piece("b ").as_bytes(), piece(odd).as_bytes(), b"data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n"]);
    let shown: String = e.iter().filter_map(|x| if let Event::Content(t) = x { Some(t.as_str()) } else { None }).collect();
    assert_eq!(shown, format!("a <b {odd}"));
    assert_eq!(e.last(), Some(&Event::Finished("stop".into())));
}

#[test]
fn streamed_tool_calls_come_whole_before_the_finish() {
    // OpenAI / DeepSeek style: id and name first, arguments in pieces, finish_reason tool_calls
    let body = concat!(
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\"查一下\"}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"pomelo_jobs\",\"arguments\":\"\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"view\\\":\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"stats\\\"}\"}},{\"index\":1,\"id\":\"call_2\",\"function\":{\"name\":\"pomelo_finance\",\"arguments\":\"{}\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}],\"usage\":{\"prompt_tokens\":9,\"completion_tokens\":3}}\n\n",
        "data: [DONE]\n\n"
    );
    let (e, ok) = parse_all(Flavor::Cloud, &[body.as_bytes()]);
    ok.unwrap();
    let calls = vec![
        ToolCall { id: "call_1".into(), name: "pomelo_jobs".into(), arguments: r#"{"view":"stats"}"#.into() },
        ToolCall { id: "call_2".into(), name: "pomelo_finance".into(), arguments: "{}".into() },
    ];
    assert_eq!(e, [Event::Reasoning("查一下".into()), Event::ToolCalls(calls.clone()), Event::Finished("tool_calls".into()), Event::Usage { prompt: 9, completion: 3, cached: 0, written: 0 }]);
}

#[test]
fn tool_requests_and_deepseek_reasoning() {
    let tools = vec![json!({ "type": "function", "function": { "name": "pomelo_jobs" } })];
    let call = ToolCall { id: "c1".into(), name: "pomelo_jobs".into(), arguments: "{}".into() };
    let msgs = [
        Msg::new("user", "旧问题"),
        Msg::new("assistant", "旧回答"),
        Msg::new("user", "q"),
        Msg { role: "assistant".into(), content: String::new(), tool_calls: vec![call], reasoning: Some("想".into()), ..Default::default() },
        Msg::tool("c1", "结果"),
    ];
    let model = |service| CloudModel { id: "x".into(), name: "X".into(), api_model: "api-x".into(), service, context_window: 131_072, max_output_tokens: 8192, thinking: Think::Switch, efforts: vec![], default_effort: None, price: None, profile: String::new() };
    let opts = Options { tools: tools.clone(), ..Default::default() };
    let ds = body(&Target::Cloud { model: model(Service::DeepSeek), key: "k".into() }, &msgs, &opts);
    assert_eq!(ds["tools"], json!(tools));
    assert!(ds.get("tool_choice").is_none());
    let m = ds["messages"].as_array().unwrap();
    assert_eq!(m[1]["reasoning_content"], ""); // every assistant message carries it when tools are on
    assert_eq!(m[3]["reasoning_content"], "想");
    assert_eq!(m[3]["tool_calls"][0], json!({ "id": "c1", "type": "function", "function": { "name": "pomelo_jobs", "arguments": "{}" } }));
    assert_eq!((m[4]["role"].as_str(), m[4]["tool_call_id"].as_str(), m[4]["content"].as_str()), (Some("tool"), Some("c1"), Some("结果")));
    assert!(m[0].get("reasoning_content").is_none());
    // other services never get reasoning back; the last round may forbid calls
    let oa = body(&Target::Cloud { model: model(Service::OpenAi), key: "k".into() }, &msgs, &Options { no_calls: true, ..opts.clone() });
    assert!(oa["messages"][3].get("reasoning_content").is_none());
    assert_eq!(oa["tool_choice"], "none");
    // no tools: plain messages as before
    let plain = body(&Target::Cloud { model: model(Service::DeepSeek), key: "k".into() }, &msgs[..3], &Options::default());
    assert_eq!(plain["messages"], json!([{ "role": "user", "content": "旧问题" }, { "role": "assistant", "content": "旧回答" }, { "role": "user", "content": "q" }]));
    assert!(plain.get("tools").is_none());
    assert!(rejected(failure::REQUEST) && !rejected(failure::NETWORK));
}

#[test]
fn openrouter_reasoning_blocks_are_put_together_and_go_back_with_the_calls() {
    let body_text = concat!(
        ": OPENROUTER PROCESSING\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"reasoning\":\"想\",\"reasoning_details\":[{\"type\":\"reasoning.text\",\"text\":\"想\",\"index\":0,\"format\":\"anthropic-claude-v1\"}]}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"reasoning\":\"一下\",\"reasoning_details\":[{\"type\":\"reasoning.text\",\"text\":\"一下\",\"index\":0}]}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"reasoning_details\":[{\"type\":\"reasoning.text\",\"text\":\"\",\"signature\":\"sig\",\"index\":0}]}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"reasoning_details\":[{\"type\":\"reasoning.encrypted\",\"data\":\"abc\",\"id\":\"tool_1\",\"index\":1,\"format\":\"google-gemini-v1\"}],\"tool_calls\":[{\"index\":0,\"id\":\"tool_1\",\"function\":{\"name\":\"pomelo_jobs\",\"arguments\":\"{}\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
        "data: [DONE]\n\n"
    );
    let details = vec![
        json!({ "type": "reasoning.text", "text": "想一下", "index": 0, "format": "anthropic-claude-v1", "signature": "sig" }),
        json!({ "type": "reasoning.encrypted", "data": "abc", "id": "tool_1", "index": 1, "format": "google-gemini-v1" }),
    ];
    let call = ToolCall { id: "tool_1".into(), name: "pomelo_jobs".into(), arguments: "{}".into() };
    let (e, ok) = parse_all(Flavor::Cloud, &[body_text.as_bytes()]);
    ok.unwrap();
    assert_eq!(e, [Event::Reasoning("想".into()), Event::Reasoning("一下".into()), Event::ReasoningDetails(details.clone()), Event::ToolCalls(vec![call.clone()]), Event::Finished("tool_calls".into())]);
    // the next round: none of the services gets them back
    let msgs = [
        Msg::new("user", "q"),
        Msg { role: "assistant".into(), content: String::new(), tool_calls: vec![call], reasoning: Some("想一下".into()), reasoning_details: details.clone(), ..Default::default() },
        Msg::tool("tool_1", "结果"),
    ];
    let model = |service| CloudModel { id: "x".into(), name: "X".into(), api_model: "api-x".into(), service, context_window: 131_072, max_output_tokens: 8192, thinking: Think::Switch, efforts: vec![], default_effort: None, price: None, profile: String::new() };
    let opts = Options { tools: vec![json!({ "type": "function", "function": { "name": "pomelo_jobs" } })], ..Default::default() };
    for service in [Service::DeepSeek, Service::OpenAi, Service::Meta, Service::Aliyun] {
        let b = body(&Target::Cloud { model: model(service), key: "k".into() }, &msgs, &opts);
        assert!(b["messages"][1].get("reasoning_details").is_none() && b["messages"][1]["content"] == "");
    }
}

#[test]
fn thinking_follows_what_the_model_can_and_a_refused_switch_is_dropped() {
    let (on, off) = (Options { thinking: Some(true), ..Default::default() }, Options { thinking: Some(false), ..Default::default() });
    let model = |service, thinking| CloudModel { id: "x".into(), name: "X".into(), api_model: "api-x".into(), service, context_window: 131_072, max_output_tokens: 8192, thinking, efforts: vec![], default_effort: None, price: None, profile: String::new() };
    let sent = |service, thinking, o: &Options| body(&Target::Cloud { model: model(service, thinking), key: "k".into() }, &[Msg::new("user", "hi")], o);
    assert_eq!(sent(Service::DeepSeek, Think::Switch, &off)["thinking"]["type"], "disabled");
    assert_eq!(sent(Service::OpenAi, Think::Switch, &off)["reasoning_effort"], "none");
    assert!(sent(Service::OpenAi, Think::Switch, &on).get("reasoning_effort").is_none());
    for t in [Think::Never, Think::Always] {
        assert!(sent(Service::DeepSeek, t, &off).get("thinking").is_none() && sent(Service::Aliyun, t, &on).get("enable_thinking").is_none() && sent(Service::OpenAi, t, &off).get("reasoning_effort").is_none());
    }
    assert!(switch_sent(&model(Service::Aliyun, Think::Switch), &off) && switch_sent(&model(Service::Aliyun, Think::Switch), &on));
    assert!(switch_sent(&model(Service::OpenAi, Think::Switch), &off) && !switch_sent(&model(Service::OpenAi, Think::Switch), &on));
    assert!(!switch_sent(&model(Service::Aliyun, Think::Always), &on) && !switch_sent(&model(Service::DeepSeek, Think::Switch), &off) && !switch_sent(&model(Service::Meta, Think::Switch), &off));
    assert!(!switch_sent(&model(Service::Aliyun, Think::Switch), &Options::default()));
    assert!(Think::Always.thinks(false) && !Think::Never.thinks(true) && Think::Switch.thinks(true) && !Think::Switch.thinks(false));
    assert!(!fixed_reasoning("google/gemini-x"));
    remember(&FIXED_REASONING, "google/gemini-x");
    remember(&FIXED_REASONING, "google/gemini-x");
    assert!(fixed_reasoning("google/gemini-x") && !fixed_reasoning("anthropic/claude-x") && !fixed_effort("google/gemini-x", "high"));
    assert_eq!(FIXED_REASONING.lock().unwrap().iter().filter(|m| *m == "google/gemini-x").count(), 1);
}

#[test]
fn effort_in_each_services_words_only_when_thinking() {
    let model = |service, thinking| CloudModel { id: "x".into(), name: "X".into(), api_model: "api-x".into(), service, context_window: 131_072, max_output_tokens: 8192, thinking, efforts: vec![], default_effort: None, price: None, profile: String::new() };
    let sent = |service, thinking, o: &Options| body(&Target::Cloud { model: model(service, thinking), key: "k".into() }, &[Msg::new("user", "hi")], o);
    let at = |e: &str| Options { thinking: Some(true), effort: Some(e.to_string()), ..Default::default() };
    let high = at("high");
    assert_eq!(sent(Service::OpenAi, Think::Switch, &high)["reasoning_effort"], "high");
    assert_eq!(sent(Service::Google, Think::Always, &at("medium"))["reasoning_effort"], "medium");
    assert_eq!(sent(Service::Meta, Think::Always, &at("low"))["reasoning_effort"], "low");
    let ds = sent(Service::DeepSeek, Think::Switch, &at("max"));
    assert_eq!((ds["thinking"]["type"].as_str(), ds["reasoning_effort"].as_str()), (Some("enabled"), Some("max")));
    assert_eq!(sent(Service::DeepSeek, Think::Always, &at("low"))["reasoning_effort"], "low");
    assert_eq!(body(&Target::Cloud { model: claude("claude-haiku-5-5", Think::Switch), key: "k".into() }, &[Msg::new("user", "hi")], &at("max"))["output_config"], json!({ "effort": "max" }));
    let a = body(&Target::Cloud { model: claude("claude-opus-5-5", Think::Always), key: "k".into() }, &[Msg::new("user", "hi")], &high);
    assert_eq!((a["thinking"]["type"].as_str(), a["output_config"]["effort"].as_str()), (Some("adaptive"), Some("high")));
    // a model's own level when none is asked
    assert!(sent(Service::OpenAi, Think::Switch, &Options { thinking: Some(true), ..Default::default() }).get("reasoning_effort").is_none());
    assert!(body(&Target::Cloud { model: claude("claude-opus-5-5", Think::Always), key: "k".into() }, &[Msg::new("user", "hi")], &Options::default()).get("output_config").is_none());
    // no level when it doesn't think this time
    let off = Options { thinking: Some(false), effort: Some("high".into()), ..Default::default() };
    assert_eq!(sent(Service::OpenAi, Think::Switch, &off)["reasoning_effort"], "none");
    assert!(sent(Service::Meta, Think::Always, &Options { effort: None, ..off.clone() }).get("reasoning_effort").is_none());
    assert!(sent(Service::DeepSeek, Think::Never, &high).get("reasoning_effort").is_none());
    let c = body(&Target::Cloud { model: claude("claude-sonnet-5", Think::Switch), key: "k".into() }, &[Msg::new("user", "hi")], &off);
    assert_eq!((c["thinking"]["type"].as_str(), c.get("output_config")), (Some("disabled"), None));
    assert!(effort_sent(&model(Service::OpenAi, Think::Switch), &high) && !effort_sent(&model(Service::OpenAi, Think::Switch), &off) && !effort_sent(&model(Service::OpenAi, Think::Never), &high));
}

#[test]
fn a_request_gets_what_it_asked_if_the_model_has_it_else_the_default() {
    let m = CloudModel { id: "h".into(), name: "H".into(), api_model: "claude-haiku-5-5".into(), service: Service::Anthropic, context_window: 1_000_000, max_output_tokens: 128_000, thinking: Think::Switch, efforts: ["low", "high", "max"].map(String::from).to_vec(), default_effort: Some("high".into()), price: None, profile: String::new() };
    let thinking = |effort: Option<&str>, max| Options { thinking: Some(true), effort: effort.map(str::to_string), max_tokens: Some(max), ..Default::default() };
    // the override, and the default for the many calls that don't choose
    assert_eq!(level_for(&m, thinking(Some("max"), 100_000)).effort.as_deref(), Some("max"));
    assert_eq!(level_for(&m, thinking(None, 100_000)).effort.as_deref(), Some("high"));
    // a level this model doesn't have (chosen for another): its default; no default: its own level
    assert_eq!(level_for(&m, thinking(Some("xhigh"), 100_000)).effort.as_deref(), Some("high"));
    let plain = CloudModel { default_effort: None, ..m.clone() };
    assert_eq!(level_for(&plain, thinking(None, 100_000)).effort, None);
    let none = CloudModel { efforts: vec![], default_effort: None, ..m.clone() };
    assert_eq!(level_for(&none, thinking(Some("max"), 100_000)).effort, None);
    // off: no level, whatever the default
    let off = Options { thinking: Some(false), max_tokens: Some(1000), ..Default::default() };
    let settled = level_for(&m, off);
    assert!(body(&Target::Cloud { model: m.clone(), key: "k".into() }, &[Msg::new("user", "hi")], &settled).get("output_config").is_none());
    assert_eq!(settled.max_tokens, Some(1000));
    // room to think that hard on a short cap; none on a long one, or when the caller counted it
    assert_eq!(level_for(&m, thinking(Some("max"), 1000)).max_tokens, Some(33_768));
    assert_eq!(level_for(&m, thinking(None, 1000)).max_tokens, Some(17_384));
    assert_eq!(level_for(&m, thinking(Some("low"), 1000)).max_tokens, Some(1000));
    assert_eq!(level_for(&m, thinking(Some("max"), 100_000)).max_tokens, Some(100_000));
    assert_eq!(level_for(&m, Options { room_fixed: true, ..thinking(Some("max"), 1000) }).max_tokens, Some(1000));
}

#[test]
fn aliyun_has_the_switch_only_and_its_content_check_is_said() {
    let model = |thinking| CloudModel { id: "q".into(), name: "Qwen".into(), api_model: "qwen3.8-max".into(), service: Service::Aliyun, context_window: 262_144, max_output_tokens: 32_768, thinking, efforts: vec![], default_effort: None, price: None, profile: String::new() };
    let sent = |thinking, o: &Options| body(&Target::Cloud { model: model(thinking), key: "sk-1".into() }, &[Msg::new("user", "hi")], o);
    let b = sent(Think::Switch, &Options { thinking: Some(true), max_tokens: Some(1000), ..Default::default() });
    assert_eq!((b["model"].as_str(), b["max_tokens"].as_i64(), b["enable_thinking"].as_bool()), (Some("qwen3.8-max"), Some(1000), Some(true)));
    assert!(b.get("reasoning_effort").is_none() && b.get("reasoning").is_none() && b.get("thinking").is_none());
    // a level only if I listed one for it (level_for)
    assert_eq!(sent(Think::Switch, &Options { thinking: Some(true), effort: Some("high".into()), ..Default::default() })["reasoning_effort"], "high");
    assert_eq!(sent(Think::Switch, &Options { thinking: Some(false), ..Default::default() })["enable_thinking"], false);
    assert!(sent(Think::Always, &Options { thinking: Some(false), ..Default::default() }).get("enable_thinking").is_none());
    assert!(sent(Think::Switch, &Options::default()).get("enable_thinking").is_none() && sent(Think::Switch, &Options::default()).get("enable_search").is_none());
    assert_eq!(sent(Think::Switch, &Options { search: true, ..Default::default() })["enable_search"], true);
    assert!(!b.to_string().contains("sk-1"));
    let on = Options { thinking: Some(true), effort: Some("high".into()), ..Default::default() };
    assert!(switch_sent(&model(Think::Switch), &on) && effort_sent(&model(Think::Switch), &on));
    assert!(inspected(r#"{"error":{"code":"data_inspection_failed","message":"Input data may contain inappropriate content."}}"#));
    assert!(inspected(r#"{"code":"DataInspectionFailed"}"#) && !inspected(r#"{"error":{"code":"invalid_parameter_error"}}"#));
    assert!(!rejected(failure::INSPECTED) && !transient(failure::INSPECTED));
    // an empty balance is no refusal of the tools
    assert!(out_of_credit(r#"{"type":"error","error":{"type":"invalid_request_error","message":"Your credit balance is too low to access the Anthropic API. Please go to Plans & Billing to upgrade or purchase credits."}}"#));
    assert!(!out_of_credit(r#"{"type":"error","error":{"type":"invalid_request_error","message":"tools.0: bad"}}"#) && !rejected(failure::CREDITS) && !transient(failure::CREDITS));
}

fn claude(api_model: &str, thinking: Think) -> CloudModel {
    CloudModel { id: "c".into(), name: "Claude".into(), api_model: api_model.into(), service: Service::Anthropic, context_window: 1_048_576, max_output_tokens: 131_072, thinking, efforts: vec![], default_effort: None, price: None, profile: String::new() }
}

#[test]
fn images_go_in_each_services_format() {
    let img = Image { media_type: "image/png".into(), data: "iVBOR".into() };
    let msgs = vec![Msg::new("system", "说中文"), Msg { role: "user".into(), content: "这是什么".into(), images: vec![img], ..Default::default() }];
    let opts = Options::default();
    let a = body(&Target::Cloud { model: claude("claude-opus-5-5", Think::Always), key: "k".into() }, &msgs, &opts);
    assert_eq!(a["messages"][0]["content"], json!([{ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "iVBOR" } }, { "type": "text", "text": "这是什么" }]));
    let o = body(&Target::Cloud { model: CloudModel { service: Service::Meta, ..claude("x", Think::Switch) }, key: "k".into() }, &msgs, &opts);
    assert_eq!(o["messages"][1]["content"], json!([{ "type": "text", "text": "这是什么" }, { "type": "image_url", "image_url": { "url": "data:image/png;base64,iVBOR" } }]));
    assert_eq!(o["messages"][0]["content"], "说中文");
    // an image looked at in a tool exchange: its own user message (OpenAI style), with the results (Anthropic)
    let call = ToolCall { id: "c1".into(), name: "pomelo_kb".into(), arguments: "{}".into() };
    let looked = vec![
        Msg::new("user", "白板上写了什么"),
        Msg { role: "assistant".into(), tool_calls: vec![call], ..Default::default() },
        Msg::tool("c1", "[1] 图片《白板.png》附在下面那条消息里"),
        Msg { role: "user".into(), content: "（这是刚才用 pomelo_kb 看的 1 张图片）".into(), images: vec![Image { media_type: "image/png".into(), data: "iVBOR".into() }], ..Default::default() },
    ];
    let or = body(&Target::Cloud { model: CloudModel { service: Service::Meta, ..claude("x", Think::Switch) }, key: "k".into() }, &looked, &opts);
    assert_eq!((or["messages"][2]["role"].as_str(), or["messages"][3]["role"].as_str(), or["messages"][3]["content"][1]["type"].as_str()), (Some("tool"), Some("user"), Some("image_url")));
    let a = body(&Target::Cloud { model: claude("claude-opus-5-5", Think::Always), key: "k".into() }, &looked, &opts);
    let last = &a["messages"][2];
    assert_eq!(a["messages"].as_array().unwrap().len(), 3);
    assert_eq!((last["role"].as_str(), last["content"][0]["type"].as_str(), last["content"][1]["type"].as_str(), last["content"][2]["type"].as_str()), (Some("user"), Some("tool_result"), Some("image"), Some("text")));
}

#[test]
fn anthropic_bodies() {
    let tools = vec![json!({ "type": "function", "function": { "name": "pomelo_todo", "description": "查待办", "parameters": { "type": "object", "properties": { "day": { "type": "string" } } } } })];
    let blocks = vec![
        json!({ "type": "thinking", "thinking": "先查", "signature": "sig-1" }),
        json!({ "type": "text", "text": "我查一下。" }),
        json!({ "type": "tool_use", "id": "toolu_1", "name": "pomelo_todo", "input": { "day": "today" } }),
        json!({ "type": "tool_use", "id": "toolu_2", "name": "pomelo_todo", "input": {} }),
    ];
    let calls = vec![
        ToolCall { id: "toolu_1".into(), name: "pomelo_todo".into(), arguments: r#"{"day":"today"}"#.into() },
        ToolCall { id: "toolu_2".into(), name: "pomelo_todo".into(), arguments: "{}".into() },
    ];
    let msgs = vec![
        Msg::new("system", "说中文"),
        Msg::new("system", "较早的对话摘要"),
        Msg::new("assistant", "（被截掉的历史开头）"),
        Msg::new("user", "第一问"),
        Msg::new("assistant", "第一答"),
        Msg::new("user", "今天有什么事"),
        Msg { role: "assistant".into(), content: "我查一下。".into(), tool_calls: calls.clone(), reasoning: Some("先查".into()), reasoning_details: blocks.clone(), ..Default::default() },
        Msg::tool("toolu_1", "两件"),
        Msg::tool("toolu_2", ""),
    ];
    let opts = Options { max_tokens: Some(500_000), thinking: Some(true), effort: None, room_fixed: false, search: false, tools: tools.clone(), no_calls: false, one_off: false, single_attempt: false };
    let b = body(&Target::Cloud { model: claude("claude-opus-5-5", Think::Always), key: "sk-ant".into() }, &msgs, &opts);
    assert_eq!((b["model"].as_str(), b["max_tokens"].as_i64(), b["stream"].as_bool()), (Some("claude-opus-5-5"), Some(131_072), Some(true)));
    assert_eq!(b["system"], "说中文\n\n较早的对话摘要");
    let m = b["messages"].as_array().unwrap();
    // starts with the user; the run's response goes back verbatim; both results in one message
    assert_eq!(m.iter().map(|x| x["role"].as_str().unwrap()).collect::<Vec<_>>(), ["user", "assistant", "user", "assistant", "user", "assistant", "user"]);
    // 柚子 opened the conversation (or a cut history starts with a reply): her words stay
    assert_eq!((m[0]["content"].as_str(), m[1]["content"][0]["type"].as_str()), (Some("（你先说）"), Some("text")));
    assert_eq!(m[3]["content"], json!([{ "type": "text", "text": "第一答" }]));
    assert_eq!(m[5]["content"], json!(blocks));
    assert_eq!(m[6]["content"], json!([{ "type": "tool_result", "tool_use_id": "toolu_1", "content": "两件" }, { "type": "tool_result", "tool_use_id": "toolu_2" }]));
    assert_eq!(b["thinking"], json!({ "type": "adaptive", "display": "summarized", "block_binding": { "prefix_mismatch_behavior": "drop_block" } }));
    assert_eq!(b["fallbacks"], "default");
    assert_eq!(b["cache_control"], json!({ "type": "ephemeral" }));
    // a one-off request (Pub2MD) writes no cache
    assert!(body(&Target::Cloud { model: claude("claude-opus-5-5", Think::Always), key: "k".into() }, &msgs, &Options { one_off: true, ..opts.clone() }).get("cache_control").is_none());
    assert_eq!(b["tools"], json!([{ "name": "pomelo_todo", "description": "查待办", "input_schema": tools[0]["function"]["parameters"] }]));
    assert!(b.get("tool_choice").is_none() && !b.to_string().contains("sk-ant"));
    assert_eq!(anthropic_betas(&claude("claude-opus-5-5", Think::Always), &opts), [BETA_BINDING, BETA_FALLBACK]);
    // without its own blocks (another service's run): rebuilt from text and calls
    let plain = Msg { reasoning_details: vec![], ..msgs[6].clone() };
    assert_eq!(anthropic_assistant(&plain), json!([{ "type": "text", "text": "我查一下。" }, { "type": "tool_use", "id": "toolu_1", "name": "pomelo_todo", "input": { "day": "today" } }, { "type": "tool_use", "id": "toolu_2", "name": "pomelo_todo", "input": {} }]).as_array().unwrap().clone());
    // thinking per model; the last round must answer
    let off = Options { thinking: Some(false), tools: tools.clone(), no_calls: true, ..Default::default() };
    let sw = claude("claude-sonnet-4-6", Think::Switch);
    let b = body(&Target::Cloud { model: sw.clone(), key: "k".into() }, &msgs[3..4], &off);
    assert_eq!((b["thinking"].clone(), b["tool_choice"].clone(), b.get("fallbacks").is_none()), (json!({ "type": "disabled" }), json!({ "type": "none" }), true));
    assert!(anthropic_betas(&sw, &off).is_empty() && switch_sent(&sw, &off));
    // a model that turned `disabled` down is asked again with thinking on
    assert_eq!(body(&Target::Cloud { model: sw.clone(), key: "k".into() }, &msgs[3..4], &Options::default())["thinking"]["type"], "adaptive");
    let never = body(&Target::Cloud { model: claude("claude-haiku-4-5", Think::Never), key: "k".into() }, &msgs[3..4], &Options { thinking: Some(true), ..Default::default() });
    assert!(never.get("thinking").is_none() && never.get("system").is_none());
}

#[test]
fn anthropic_cache_breakpoints_where_marked() {
    // the main conversation: after the summaries and after the history's last message, not the question
    let msgs = vec![
        Msg::new("system", "底子和人设"),
        Msg { cache: true, ..Msg::new("system", "更早的摘要") },
        Msg::new("user", "旧问"),
        Msg { cache: true, ..Msg::new("assistant", "旧答") },
        Msg::new("user", "这一句\n\n【想起的旧片段】"),
    ];
    let target = Target::Cloud { model: claude("claude-sonnet-5-5", Think::Switch), key: "k".into() };
    let b = body(&target, &msgs, &Options::default());
    assert!(b.get("cache_control").is_none());
    assert_eq!(b["system"], json!([{ "type": "text", "text": "底子和人设" }, { "type": "text", "text": "更早的摘要", "cache_control": { "type": "ephemeral" } }]));
    let m = b["messages"].as_array().unwrap();
    assert_eq!(m[1]["content"], json!([{ "type": "text", "text": "旧答", "cache_control": { "type": "ephemeral" } }]));
    assert_eq!(m[2]["content"], "这一句\n\n【想起的旧片段】");
    assert_eq!(b.to_string().matches("cache_control").count(), 2);
    // a one-off request ignores the marks
    let one = body(&target, &msgs, &Options { one_off: true, ..Default::default() });
    assert!(!one.to_string().contains("cache_control"));
}

#[test]
fn anthropic_stream_thinking_text_and_tool_calls() {
    let sse = concat!(
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"usage\":{\"input_tokens\":100,\"cache_read_input_tokens\":900,\"output_tokens\":1}}}\n\n",
        "event: ping\ndata: {\"type\":\"ping\"}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\",\"signature\":\"\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"先查待\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"办\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"EqQB\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"我查一下。\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\",\"signature\":\"\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"查今天的\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"Zz\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":2}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":3,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"pomelo_todo\",\"input\":{}}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":3,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"day\\\":\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":3,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"今天\\\"}\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":3}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":42}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
    );
    // split inside a multi-byte character
    let bytes = sse.as_bytes();
    let cut = sse.find("待").unwrap() + 1;
    let (events, verdict) = parse_all(Flavor::Anthropic, &[&bytes[..cut], &bytes[cut..]]);
    verdict.unwrap();
    let reasoning: String = events.iter().filter_map(|e| if let Event::Reasoning(t) = e { Some(t.as_str()) } else { None }).collect();
    let content: String = events.iter().filter_map(|e| if let Event::Content(t) = e { Some(t.as_str()) } else { None }).collect();
    assert_eq!((reasoning.as_str(), content.as_str()), ("先查待办\n\n查今天的", "我查一下。"));
    let details = events.iter().find_map(|e| if let Event::ReasoningDetails(d) = e { Some(d.clone()) } else { None }).unwrap();
    assert_eq!(
        details,
        vec![
            json!({ "type": "thinking", "thinking": "先查待办", "signature": "EqQB" }),
            json!({ "type": "text", "text": "我查一下。" }),
            json!({ "type": "thinking", "thinking": "查今天的", "signature": "Zz" }),
            json!({ "type": "tool_use", "id": "toolu_1", "name": "pomelo_todo", "input": { "day": "今天" } }),
        ]
    );
    let tail: Vec<&Event> = events.iter().skip_while(|e| !matches!(e, Event::ReasoningDetails(_))).collect();
    assert_eq!(tail[1], &Event::ToolCalls(vec![ToolCall { id: "toolu_1".into(), name: "pomelo_todo".into(), arguments: r#"{"day":"今天"}"#.into() }]));
    assert_eq!(tail[2], &Event::Finished("tool_calls".into()));
    assert_eq!(tail[3], &Event::Usage { prompt: 1000, completion: 42, cached: 900, written: 0 });
    // replayed next round exactly as received
    let next = Msg { role: "assistant".into(), content: content.clone(), tool_calls: vec![ToolCall { id: "toolu_1".into(), name: "pomelo_todo".into(), arguments: "{}".into() }], reasoning_details: details.clone(), ..Default::default() };
    assert_eq!(anthropic_assistant(&next), details);
}

#[test]
fn anthropic_stream_endings() {
    let start = "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":5}}}\n\n";
    let text = |t: &str| format!("data: {{\"type\":\"content_block_start\",\"index\":0,\"content_block\":{{\"type\":\"text\",\"text\":\"\"}}}}\n\ndata: {{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{{\"type\":\"text_delta\",\"text\":\"{t}\"}}}}\n\ndata: {{\"type\":\"content_block_stop\",\"index\":0}}\n\n");
    let stop = |r: &str| format!("data: {{\"type\":\"message_delta\",\"delta\":{{\"stop_reason\":\"{r}\"}},\"usage\":{{\"output_tokens\":3}}}}\n\ndata: {{\"type\":\"message_stop\"}}\n\n");
    for (r, want) in [("end_turn", "stop"), ("max_tokens", "length"), ("refusal", "content_filter"), ("pause_turn", "stop"), ("something_new", "stop")] {
        let all = format!("{start}{}{}", text("好"), stop(r));
        let (events, verdict) = parse_all(Flavor::Anthropic, &[all.as_bytes()]);
        verdict.unwrap();
        assert!(events.contains(&Event::Finished(want.into())), "{r}");
    }
    // cut before message_stop / message_delta
    let (_, verdict) = parse_all(Flavor::Anthropic, &[format!("{start}{}", text("好")).as_bytes()]);
    assert_eq!(verdict.unwrap_err(), failure::INTERRUPTED);
    // an error event (overloaded) shows only the fixed text
    let err = format!("{start}event: error\ndata: {{\"type\":\"error\",\"error\":{{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}}}\n\n");
    let (_, verdict) = parse_all(Flavor::Anthropic, &[err.as_bytes()]);
    assert_eq!(verdict.unwrap_err(), failure::UNAVAILABLE);
    // another model took over mid-reply: only the text before it stays with the response
    let fallback = format!(
        "{start}data: {{\"type\":\"content_block_start\",\"index\":0,\"content_block\":{{\"type\":\"thinking\",\"thinking\":\"\",\"signature\":\"\"}}}}\n\ndata: {{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{{\"type\":\"signature_delta\",\"signature\":\"s\"}}}}\n\ndata: {{\"type\":\"content_block_stop\",\"index\":0}}\n\n{}data: {{\"type\":\"content_block_start\",\"index\":2,\"content_block\":{{\"type\":\"fallback\",\"from\":{{\"model\":\"a\"}},\"to\":{{\"model\":\"b\"}}}}}}\n\ndata: {{\"type\":\"content_block_stop\",\"index\":2}}\n\n{}{}",
        text("前半"),
        text("后半"),
        stop("end_turn")
    );
    let (events, verdict) = parse_all(Flavor::Anthropic, &[fallback.as_bytes()]);
    verdict.unwrap();
    let details = events.iter().find_map(|e| if let Event::ReasoningDetails(d) = e { Some(d.clone()) } else { None }).unwrap();
    assert_eq!(details, vec![json!({ "type": "text", "text": "前半" }), json!({ "type": "text", "text": "后半" })]);
}

#[test]
fn google_signatures_go_back_on_their_calls() {
    let body_sse = concat!(
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"type\":\"function\",\"function\":{\"name\":\"pomelo_todo\",\"arguments\":\"{}\"},\"extra_content\":{\"google\":{\"thought_signature\":\"SIG\"}}},{\"index\":1,\"id\":\"c2\",\"type\":\"function\",\"function\":{\"name\":\"pomelo_notes\",\"arguments\":\"{}\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}],\"usage\":{\"prompt_tokens\":9,\"completion_tokens\":2}}\n\n",
    );
    // no [DONE]: Google's stream may just end
    let mut p = Parser::new(Flavor::Cloud).google();
    let mut events = p.push(body_sse.as_bytes()).unwrap();
    events.extend(p.finish().unwrap());
    p.verdict().unwrap();
    assert!(Parser::new(Flavor::Cloud).verdict().is_err());
    let details = events.iter().find_map(|e| if let Event::ReasoningDetails(d) = e { Some(d.clone()) } else { None }).unwrap();
    let calls = events.iter().find_map(|e| if let Event::ToolCalls(c) = e { Some(c.clone()) } else { None }).unwrap();
    let model = CloudModel { id: "g".into(), name: "Gemini".into(), api_model: "gemini-3-flash".into(), service: Service::Google, context_window: 1_048_576, max_output_tokens: 65_536, thinking: Think::Switch, efforts: vec![], default_effort: None, price: None, profile: String::new() };
    let msgs = [Msg::new("user", "今天"), Msg { role: "assistant".into(), tool_calls: calls, reasoning_details: details.clone(), ..Default::default() }, Msg::tool("c1", "两件"), Msg::tool("c2", "无")];
    let b = body(&Target::Cloud { model: model.clone(), key: "k".into() }, &msgs, &Options { thinking: Some(false), ..Default::default() });
    assert_eq!(b["messages"][1]["tool_calls"][0]["extra_content"], json!({ "google": { "thought_signature": "SIG" } }));
    assert!(b["messages"][1]["tool_calls"][1].get("extra_content").is_none() && b["messages"][1].get("reasoning_details").is_none());
    assert_eq!((b["max_tokens"].as_i64(), b["reasoning_effort"].as_str()), (Some(65_536), Some("none")));
    assert!(switch_sent(&model, &Options { thinking: Some(false), ..Default::default() }));
    // another service never gets Google's entries back, and its own stream keeps no extras
    let or = CloudModel { service: Service::Meta, ..model };
    assert!(body(&Target::Cloud { model: or, key: "k".into() }, &msgs, &Options::default())["messages"][1].get("reasoning_details").is_none());
    let mut p = Parser::new(Flavor::Cloud);
    let events = p.push(body_sse.as_bytes()).unwrap();
    assert!(!events.iter().any(|e| matches!(e, Event::ReasoningDetails(_))));
}

/// The real HTTP path against a fake SSE server on a random local port.
#[test]
fn http_stream_end_to_end() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut buf = [0u8; 8192];
        let n = s.read(&mut buf).unwrap();
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        let events = ["data: {\"choices\":[{\"delta\":{\"content\":\"你\"}}]}\n\n", "data: {\"choices\":[{\"delta\":{\"content\":\"好\"},\"finish_reason\":\"stop\"}]}\n\n", "data: [DONE]\n\n"];
        write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").unwrap();
        for e in events {
            s.write_all(e.as_bytes()).unwrap();
            s.flush().unwrap();
            std::thread::sleep(Duration::from_millis(10));
        }
        req
    });
    let got = tauri::async_runtime::block_on(async move {
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let resp = client.post(format!("http://127.0.0.1:{port}/v1/chat/completions")).json(&body(&Target::Cloud { model: CloudModel { service: Service::Meta, ..claude("m", Think::Switch) }, key: "k".into() }, &[Msg::new("user", "hi")], &Options::default())).send().await.unwrap();
        let mut events = vec![];
        read_sse(resp, Parser::new(Flavor::Cloud), &mut |e| events.push(e)).await.map(|_| events)
    })
    .unwrap();
    assert_eq!(got, [Event::Content("你".into()), Event::Content("好".into()), Event::Finished("stop".into())]);
    let req = server.join().unwrap();
    assert!(req.contains("\"stream\":true") && req.contains("\"model\":\"m\""), "{req}");
}

#[test]
fn mock_streams_reasoning_then_reply() {
    let mut events = vec![];
    tauri::async_runtime::block_on(mock_stream(true, &[Msg::new("user", "hi")], &Options::default(), &mut |e| events.push(e))).unwrap();
    let reasoning: String = events.iter().filter_map(|e| if let Event::Reasoning(t) = e { Some(t.as_str()) } else { None }).collect();
    let content: String = events.iter().filter_map(|e| if let Event::Content(t) = e { Some(t.as_str()) } else { None }).collect();
    assert_eq!((reasoning.as_str(), content.as_str()), (MOCK_REASONING, MOCK_REPLY));
    let mut sink = |_| {};
    assert!(tauri::async_runtime::block_on(mock_stream(false, &[Msg::new("user", "失败测试")], &Options::default(), &mut sink)).is_err());
}

#[test]
fn json_is_read_through_fences_and_chatter() {
    assert_eq!(json_in("好的：\n```json\n{\"a\": 1}\n```\n希望有用"), Some(serde_json::json!({ "a": 1 })));
    assert_eq!(json_in("[\"x\", \"y\"] 以上"), Some(serde_json::json!(["x", "y"])));
    assert_eq!(json_in("{不是 json} 然后 {\"b\": 2}"), Some(serde_json::json!({ "b": 2 })));
    assert_eq!(json_in("没有"), None);
}
