use nsh_app_lab_scanner::core::database::AppDatabase;
use nsh_app_lab_scanner::core::models::OcrResponse;
use nsh_app_lab_scanner::core::normalizer::{clean_biomarker_name, combined_text_score, normalize_unit};
use nsh_app_lab_scanner::core::ocr::parse_deepseek_page_text;
use nsh_app_lab_scanner::core::pipeline::{demo_ocr_response, parse_ocr_response};
use nsh_app_lab_scanner::shell::shell;
use nsh_app_lab_scanner::store::AppStore;
use nsh_base::theme;
use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Points, Root, Size};
use nsh_testing::Headless;

#[component]
fn TestApp() -> impl IntoElement {
    let store = AppStore::open_in_memory();
    view()
        .flex_1()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(shell(store))
}

#[test]
fn normalizer_and_pipeline_work_end_to_end() {
    assert_eq!(
        clean_biomarker_name("  血浆醛固酮（立位）*# "),
        "血浆醛固酮立位"
    );
    assert_eq!(normalize_unit(Some("mlU/L")).as_deref(), Some("mIU/L"));
    assert_eq!(normalize_unit(Some("umol/l")).as_deref(), Some("umol/L"));
    assert!(combined_text_score("血浆醛固酮", "血浆醛固酮浓度") > 0.7);

    let db = AppDatabase::open_in_memory().unwrap();
    let dict = db.load_dictionary_bundle().unwrap();
    let ocr = demo_ocr_response();
    let (items, posture, _date) = parse_ocr_response(&ocr, &dict);

    assert_eq!(posture, "UPRIGHT");
    assert_eq!(items.len(), 5);
    assert_eq!(items[0].biomarker_code.as_deref(), Some("PAC"));
    assert!((items[0].normalized_value.unwrap() - 22.5).abs() < 1e-6);
    assert_eq!(items[1].biomarker_code.as_deref(), Some("DRC"));
    assert_eq!(items[2].biomarker_code.as_deref(), Some("K_SERUM"));
    assert_eq!(items[3].biomarker_code.as_deref(), Some("PRA"));
}

#[test]
fn headless_ui_loads_demo_saves_and_shows_dashboard() -> Result<(), String> {
    let config = EngineConfig {
        viewport: Size::new(Points(1120.0), Points(800.0)),
        ..EngineConfig::new(Root::of::<TestApp>())
    };
    let mut app = Headless::start(config).map_err(|e| format!("{e:?}"))?;

    app.wait_for("加载模拟化验单")?;
    app.press("加载模拟化验单")?;
    app.wait_for("3. 解析结果核对 (5 项)")?;
    app.wait_for("血浆醛固酮浓度 : 225 pg/mL")?;
    app.wait_for("↑ 高")?;

    app.press("确认保存")?;
    app.wait_for("已事务保存至 SQLite 并更新个人映射记忆")?;

    app.press("趋势看板")?;
    app.wait_for("跨期对比透视表 (已换算至标准单位)")?;
    app.wait_for("方法学隔离提示: PRA (血浆肾素活性, ng/mL/h) 与 DRC (直接肾素浓度, uIU/mL) 已作为两条独立曲线渲染，严禁合并换算。")?;
    Ok(())
}

#[test]
fn headless_ui_mobile_bottom_bar_and_review_controls() -> Result<(), String> {
    let config = EngineConfig {
        viewport: Size::new(Points(390.0), Points(844.0)),
        ..EngineConfig::new(Root::of::<TestApp>())
    };
    let mut app = Headless::start(config).map_err(|e| format!("{e:?}"))?;

    app.wait_for("选择本地图片")?;
    app.wait_for("选择 OCR JSON")?;
    app.wait_for("识别/解析")?;
    app.wait_for("趋势看板")?;
    app.wait_for("识别录入")?;

    app.press("加载模拟化验单")?;
    app.wait_for("3. 解析结果核对 (5 项)")?;

    app.press("趋势看板")?;
    app.wait_for("暂无已保存的化验单记录，请先在「识别核对」页加载并保存。")?;

    app.press("识别录入")?;
    app.wait_for("3. 解析结果核对 (5 项)")?;
    Ok(())
}

#[test]
fn deepseek_rich_layout_parses_into_structured_lab_items() {
    let raw_page = r#"
<｜ref｜>采集时间：2018-9-20 8:06:30<｜/ref｜><｜box｜>[[650, 120, 920, 145]]<｜/box｜>
<｜ref｜>ALD2<｜/ref｜><｜box｜>[[40, 320, 100, 345]]<｜/box｜>
<｜ref｜>醛固酮（立位）<｜/ref｜><｜box｜>[[120, 320, 300, 345]]<｜/box｜>
<｜ref｜>747.388 ↑<｜/ref｜><｜box｜>[[420, 320, 520, 345]]<｜/box｜>
<｜ref｜>pg/mL<｜/ref｜><｜box｜>[[560, 320, 640, 345]]<｜/box｜>
<｜ref｜>40--310<｜/ref｜><｜box｜>[[720, 320, 840, 345]]<｜/box｜>
<｜ref｜>Ren1<｜/ref｜><｜box｜>[[40, 380, 100, 405]]<｜/box｜>
<｜ref｜>肾素（卧位）<｜/ref｜><｜box｜>[[120, 380, 300, 405]]<｜/box｜>
<｜ref｜>1.0 ↓<｜/ref｜><｜box｜>[[420, 380, 500, 405]]<｜/box｜>
<｜ref｜>pg/mL<｜/ref｜><｜box｜>[[560, 380, 640, 405]]<｜/box｜>
"#;

    let blocks = parse_deepseek_page_text(raw_page, 0);
    let ocr = OcrResponse {
        image_width: 1000,
        image_height: 1000,
        blocks,
    };

    let db = AppDatabase::open_in_memory().unwrap();
    let dict = db.load_dictionary_bundle().unwrap();
    let (items, _posture, date) = parse_ocr_response(&ocr, &dict);

    assert_eq!(date.as_deref(), Some("2018-09-20"));
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].biomarker_code.as_deref(), Some("PAC"));
    assert!((items[0].normalized_value.unwrap() - 74.7388).abs() < 1e-4);
    assert_eq!(items[1].biomarker_code.as_deref(), Some("DRC"));
    assert!((items[1].normalized_value.unwrap() - 1.67).abs() < 1e-4);
}

#[test]
fn deepseek_html_table_layout_parses_into_structured_lab_items() {
    let raw_page = r#"
<｜ref｜>text<｜/ref｜><｜box｜>[[50, 50, 900, 120]]<｜/box｜>
采集时间：2018-9-20 8:06:30
<｜ref｜>table<｜/ref｜><｜box｜>[[40, 200, 960, 800]]<｜/box｜>
<table>
  <tr><td>代号</td><td>项目</td><td>结果</td><td>单位</td><td>参考区间</td></tr>
  <tr><td>ALD2</td><td>醛固酮（立位）</td><td>747.388 ↑</td><td>pg/mL</td><td>40--310</td></tr>
  <tr><td>Ren1</td><td>肾素（卧位）</td><td>1.0 ↓</td><td>pg/mL</td><td>4--24</td></tr>
</table>
"#;

    let blocks = parse_deepseek_page_text(raw_page, 0);
    let ocr = OcrResponse {
        image_width: 1000,
        image_height: 1000,
        blocks,
    };

    let db = AppDatabase::open_in_memory().unwrap();
    let dict = db.load_dictionary_bundle().unwrap();
    let (items, _posture, date) = parse_ocr_response(&ocr, &dict);

    assert_eq!(date.as_deref(), Some("2018-09-20"));
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].biomarker_code.as_deref(), Some("PAC"));
    assert!((items[0].normalized_value.unwrap() - 74.7388).abs() < 1e-4);
    assert_eq!(items[1].biomarker_code.as_deref(), Some("DRC"));
    assert!((items[1].normalized_value.unwrap() - 1.67).abs() < 1e-4);
}

#[test]
fn headless_ui_pick_images_and_pick_json_work_with_picker_api() -> Result<(), String> {
    use nsh_core::ImageData;
    use nsh_core::picker::{Pick, PickedFile};

    let config = EngineConfig {
        viewport: Size::new(Points(1120.0), Points(800.0)),
        ..EngineConfig::new(Root::of::<TestApp>())
    };
    let mut app = Headless::start(config).map_err(|e| format!("{e:?}"))?;
    app.wait_for("选择本地图片")?;

    // 1. Cancel image pick -> status shows "已取消选择" and Pick::Images(limit=1) was requested
    app.press("选择本地图片")?;
    app.wait_for("已取消选择")?;
    let picks = app.picks();
    assert_eq!(picks.len(), 1);
    match &picks[0] {
        Pick::Images(req) => assert_eq!(req.limit, 1),
        other => panic!("expected Pick::Images, got {other:?}"),
    }

    // 2. Empty image bytes -> real error reported, never fake success
    app.on_pick(|_| vec![PickedFile::new("empty.png", "image/png", ImageData::new(Vec::<u8>::new()))]);
    app.press("选择本地图片")?;
    app.wait_for("读取所选图片失败：文件内容为空")?;

    // 3. Cancel JSON pick -> status shows "已取消选择" and Pick::Files(limit=1, json) was requested
    app.on_pick(|_| Vec::new());
    app.press("选择 OCR JSON")?;
    app.wait_for("已取消选择")?;
    let picks = app.picks();
    assert_eq!(picks.len(), 3);
    match &picks[2] {
        Pick::Files(req) => {
            assert_eq!(req.limit, 1);
            assert!(
                req.filters
                    .iter()
                    .any(|f| f.extensions.iter().any(|ext| ext == "json")),
                "expected json filter in FilePickRequest"
            );
        }
        other => panic!("expected Pick::Files, got {other:?}"),
    }

    // 4. Valid JSON bytes -> parsed into lab items
    let json_bytes = serde_json::to_vec(&demo_ocr_response()).map_err(|e| e.to_string())?;
    app.on_pick(move |_| {
        vec![PickedFile::new(
            "sample.json",
            "application/json",
            ImageData::new(json_bytes.clone()),
        )]
    });
    app.press("选择 OCR JSON")?;
    app.wait_for("已解析本地 OCR JSON: sample.json")?;
    app.wait_for("3. 解析结果核对 (5 项)")?;

    // 5. Oversized JSON (TooLarge, bytes not read) -> says it was too large, not "empty"
    app.on_pick(|_| vec![PickedFile::too_large("big.json", "application/json", 600_000_000)]);
    app.press("选择 OCR JSON")?;
    app.wait_for("所选 JSON 文件过大（600000000 字节），未读取")?;

    Ok(())
}

#[test]
fn header_metadata_rows_and_duplicate_blocks_do_not_produce_extra_items() {
    let raw_page = r#"
<｜ref｜>text<｜/ref｜><｜box｜>[[50, 50, 900, 120]]<｜/box｜>
采集时间：2018-9-20 8:06:30
样本号: 5
年龄: 42
住院号: 100234
第 1 页
血浆醛固酮浓度 747.388 pg/mL 高
直接肾素浓度 4.2 ↓ mIU/L
未知肌酐项目X 1.2 mg/dL
样本号: 5
样本号: 5
"#;

    let mut blocks = parse_deepseek_page_text(raw_page, 0);
    // Also simulate duplicate OCR block on the same row (same text & overlapping bbox)
    if let Some(first_ald) = blocks.iter().find(|b| b.text.contains("血浆醛固酮")).cloned() {
        blocks.push(first_ald);
    }

    let ocr = OcrResponse {
        image_width: 1000,
        image_height: 1000,
        blocks,
    };

    let db = AppDatabase::open_in_memory().unwrap();
    let dict = db.load_dictionary_bundle().unwrap();
    let (items, _posture, date) = parse_ocr_response(&ocr, &dict);

    assert_eq!(date.as_deref(), Some("2018-09-20"));
    assert_eq!(
        items.len(),
        3,
        "expected only 3 lab items (2 matched + 1 unknown lab item), got: {:#?}",
        items
            .iter()
            .map(|it| (&it.raw_name, it.raw_value, &it.raw_unit, it.confidence))
            .collect::<Vec<_>>()
    );
    assert_eq!(items[0].biomarker_code.as_deref(), Some("PAC"));
    assert_eq!(items[1].biomarker_code.as_deref(), Some("DRC"));
    assert_eq!(items[2].raw_name, "未知肌酐项目X");
}
