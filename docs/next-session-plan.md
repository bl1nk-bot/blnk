# Next Session Mission & Specification: NSH Modernization for `apps/blnk-tui`

> **คำสั่งโดยตรงจากผู้ใช้**:
> "กูเข้าใจ แต่ไม่ได้หมายความว่ากูเป็นคนเขียน กูเป็นคนสั่ง ส่วนมันเป็นคนเขียนซึ่งกูจะเอาไม่ใช่ไม่เอา แต่กูจะเลาะของเก่าแล้วค่อยๆ ต่อของใหม่ ด้วย NSH... คือโละได้นะ แต่ไม่ใช่การโละแบบโง่ๆ มึงต้องจดฟีเจอร์ของเดิมที่มีอยู่ทั้งหมดก่อนค่อยโละ แค่จดไว้ว่าฟีเจอร์นั้นทำอะไร... แล้วค่อยๆ มาทำด้วย rust ให้ครบตามเดิม หรือถ้าตัวไหนใช้ได้เลยโดยไม่ต้องทำอะไรหรือเปลี่ยนอะไรอันนั้นยิ่งดี... ห้ามตัดโง่ๆ ถ้ามันใช้ได้ เพราะต้องเก็บประวัติอยู่แล้ว"

---

## 1. เป้าหมายหลักในเซสชั่นหน้า (Core Objective)

ค่อยๆ ถอด/เลาะของเก่าใน `apps/blnk-tui` ออกทีละส่วน แล้วเริ่มต่อของใหม่ด้วย NSH (`nsh_core::mobile`, `nsh_core::prelude`, `nsh_base`, `nsh/desktop`) โดย:
1. **ห้ามตัด/ลบโค้ดที่มีประโยชน์ทิ้งเด็ดขาด**: ต้องตรวจสอบเทียบกับ [`docs/tui-feature-inventory.md`](file:///d:/01work/Active/orgs/bl1nk-bot/blnk/docs/tui-feature-inventory.md) เสมอ
2. **รักษา Group 1 (Core Working Features) ไว้ 100%**:
   - `wrapping.rs` (Unicode/URL-aware text wrap, 2 tests passing)
   - `width.rs` (Halfwidth/Fullwidth East Asian width calculations, 3 tests passing)
   - `color.rs` (Opaque/transparent color blending, CIELAB perceptual distance, 6 tests passing)
   - `shimmer.rs` (Animated terminal gradient shimmer effect)
   - `terminal_palette.rs` (XTerm 256 / ANSI cube conversion, 3 tests passing)
   - `terminal_hyperlinks.rs` (OSC 8 terminal hyperlinks)
   - `render/` (`line_utils.rs`, `markdown.rs`, `records.rs`)
   - ระบบ Error Types (`BlnkError`) ที่ใช้ร่วมกันกับ core crate
3. **โฟกัสการเปลี่ยนถ่ายทีละจุด**:
   - เริ่มจาก **Group 3 (Stubs/Placeholders)**: `proto.rs`, `windows_console.rs`, `pets.rs`
   - ตามด้วย **Group 2 (Integrations)**: เชื่อมต่อ `notifications.rs`, `keyboard_modes.rs`, `workspace_messages.rs` เข้ากับ NSH API

---

## 2. ข้อมูลจำเพาะ NSH API (NSH Technical Specification)

NSH ให้ความสามารถเฉพาะทางของ mobile (iOS & Android) และ cross-platform:
- Rust imports: `nsh_core::mobile::{TabBarItem, tab_bar}`, `nsh_core::prelude::*`
- Platform availability: `isAvailable` (true บน iOS, iOS simulator, Mac Catalyst, Android)
- Desktop/Web: ส่วนเนื้อหาใช้ `Tabs` จาก `nsh_base`

### โครงสร้าง TabBar Navigation ตัวอย่าง:
```rust
use nsh_core::{
    mobile::{TabBarItem, tab_bar},
    prelude::*,
};

fn sections() -> impl IntoElement {
    let section = signal(0u32);
    view()
        .flex_1()
        .child(text(move || match section.get() {
            0 => "Records",
            1 => "Stats",
            2 => "Terminal",
            _ => "Settings",
        }))
        .child(
            tab_bar()
                .items(vec![
                    TabBarItem::new("Records").icon("list.bullet"),
                    TabBarItem::new("Stats").icon("chart.bar"),
                    TabBarItem::new("Terminal").icon("terminal"),
                    TabBarItem::new("Settings").icon("gear"),
                ])
                .selected_index(section)
                .on_change(move |index: &u32| section.set(*index))
                .absolute()
                .left_0()
                .right_0()
                .bottom_0(),
        )
}
```

### Mobile Capabilities ที่ต้องรองรับ:
- **`TabBar` / `TabBarItem`**: จัดการ Top-level navigation ระหว่าง sections (Records, Stats, Terminal, Settings)
- **`InputAccessoryView`**: Bar เหนือ keyboard บน iOS (nativeID, style, children)
- **`BackHandler`**: ดักจับปุ่ม Back ของ Android สำหรับ navigation stack
- **Signal & Event Binding**: ใช้ `signal(...)` สำหรับ reactive state และ `on_change(...)` สำหรับการตอบสนองต่อ user input

---

## 3. ขั้นตอนการทำงานที่ต้องปฏิบัติตาม (Execution Steps)

1. **Step 1: เตรียม NSH Dependencies**:
   - ตรวจสอบ crate / path ของ `nsh_core` หรือ NSH ecosystem ที่จะนำมาใส่ใน workspace dependencies
   - คง `ratatui` / `crossterm` ไว้ควบคู่กันสำหรับ CLI/Terminal target
2. **Step 2: เริ่มจากสถาปัตยกรรม Shell & Navigation**:
   - ออกแบบ UI Shell ที่รองรับทั้ง Terminal mode (Ratatui/Crossterm) และ NSH mode (Mobile/Desktop view)
   - เชื่อมต่อ top-level navigation (`sections`)
3. **Step 3: ต่อ Core Data Stream**:
   - ดึงข้อมูลจาก `blnk` daemon (Stream 0 Protobuf Session & Stream N SWSP Data) เข้ามาแสดงผลใน View
4. **Step 4: รัน Verification ตลอดทาง**:
   - `cargo check --workspace`
   - `cargo clippy --workspace -- -D warnings`
   - `cargo test --workspace`

---

## 4. กฎเหล็กประจำตัว (SoloFounder Identity & User Rules)

1. **ห้ามเดา ห้ามโกหก**: หากพบข้อผิดพลาดหรือทำอะไรไม่สำเร็จ ให้ยอมรับและรายงานทันที ห้ามแอบรัน tool ปกปิดความผิด
2. **คำสั่งสั่งทำคือการยืนยันแล้ว**: ไม่ถามยืนยันซ้ำซ้อน 2-3 รอบ ลงมือปฏิบัติทันที
3. **One Goal at a Time**: ทำทีละโมดูล ไม่แตกงานกระจัดกระจายจนพังทั้งระบบ

---

## 5. แผนที่การอ่านคู่มือเฉพาะทาง (Skill & Reference Navigation Map)
> **กฎสำคัญสำหรับ Agent เซสชั่นถัดไป**: ห้ามอ่านทั้งโฟลเดอร์แบบเหวี่ยงแหเพื่อประหยัดโทเค็น ให้เปิดอ่านเฉพาะไฟล์และหัวข้อที่แมพไว้กับงานนั้นๆ โดยตรงเท่านั้น!

| เนื้องานใน `apps/blnk-tui` / UI | สิ่งที่ต้องทำ | ไฟล์คู่มือการเขียนโค้ด (Coding Ref) | ไฟล์คู่มือการออกแบบ (Design Ref) |
|---|---|---|---|
| **A. Shell, Window & Root Setup** | สร้าง Root View, Window Frame, Lifecycle | `.agents/skills/gpui-kit/references/coding-guides.md`<br>↳ หัวข้อ: `## Bootstrap and root ownership` และ `## Choose the right unit`<br>↳ ตัวอย่าง: `.agents/skills/gpui-kit/references/recipes.md` | `.agents/skills/gpui-kit-design-guides/references/design-guides.md`<br>↳ หัวข้อ: `## Layout patterns` (Window chrome, Sidebars, Resizable regions) |
| **B. Navigation & Tabs** | แถบสลับหน้า (Records, Stats, Terminal, Settings) | `.agents/skills/gpui-kit/references/conventions.md`<br>↳ หมวด: Tabs / Navigation component contract<br>↳ และ: `coding-guides.md` หัวข้อ `## Events, actions, and focus` | `.agents/skills/gpui-kit-design-guides/references/design-guides.md`<br>↳ หัวข้อ: `## Components and composition` และ `## Start from the task` |
| **C. Terminal Buffer & Stream View** | สตรีมข้อความ PTY (Stream N), ANSI render, Log Viewer | `.agents/skills/gpui-kit/references/gpui/async.md`<br>↳ และ `coding-guides.md` หัวข้อ `## Async work and side effects` (`cx.spawn`, `Task`)<br>↳ และ `coding-guides.md` หัวข้อ `## Lists, tables, and large data` (`VirtualList`) | `.agents/skills/gpui-kit-design-guides/references/design-guides.md`<br>↳ หัวข้อ: `## Designing data-heavy interfaces` (Dense inspectors & Log views) |
| **D. Records, Stats & Device Lists** | แสดงตารางอุปกรณ์, Session metadata, ประวัติการเชื่อมต่อ | `.agents/skills/gpui-kit/references/gpui/element-id.md`<br>↳ และ `coding-guides.md` หัวข้อ `## Stable identity` (ห้ามใช้ list index ทำ id) | `.agents/skills/gpui-kit-design-guides/references/design-guides.md`<br>↳ หัวข้อ: `## Designing data-heavy interfaces` (Tables, Lists, Empty states) |
| **E. Dialog, Modal, Sheets & Prompts** | ยืนยัน PIN, แสดง SAS code, Modal แจ้งเตือน | `.agents/skills/gpui-kit/references/gpui/focus-handle.md`<br>↳ และ `coding-guides.md` หัวข้อ `## Events, actions, and focus` | `.agents/skills/gpui-kit-design-guides/references/design-guides.md`<br>↳ หัวข้อ: `## Feedback and overlays` (Escape dismiss, Focus trap, Dialog vs Sheet) |
| **F. Themes & Color Palette** | เชื่อม terminal palette กับ Theme tokens | `.agents/skills/gpui-kit/references/coding-guides.md`<br>↳ หัวข้อ: `## Theme and styling` (`cx.theme()`, semantic tokens ห้ามใช้ raw hex) | `.agents/skills/gpui-kit-design-guides/references/design-guides.md`<br>↳ หัวข้อ: `## Visual language` (Color, Typography, Density) |
| **G. UI Integration Testing** | เขียนชุดทดสอบ UI component | `.agents/skills/gpui-kit/references/gpui/test.md`<br>↳ และ `.agents/skills/gpui-kit/references/gpui/test-reference.md` (`#[gpui_kit::test]`, `TestAppContext`) | `.agents/skills/gpui-kit-design-guides/references/design-guides.md`<br>↳ หัวข้อ: `## Design review checklist` |


