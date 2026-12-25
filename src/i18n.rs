//! Rust 侧文案（toast、确认框、列表元信息）的轻量 i18n。
//! Slint 界面文案由 ui/i18n 的 @tr 资源负责，这里只处理 app.rs / storage.rs 动态生成的字符串。

pub fn tr(lang: &str, zh: &str) -> String {
    if lang == "en" {
        match zh {
            "已收藏，不能删除。" => "Favorite items cannot be deleted.",
            "确定要删除这条记录吗？此操作无法恢复。" => {
                "Delete this record? This cannot be undone."
            }
            "确定要删除选中的 {} 条记录吗？此操作无法恢复。" => {
                "Delete the {} selected records? This cannot be undone."
            }
            "确定要清空所有非收藏的历史记录吗？此操作无法恢复。" => {
                "Clear all non-favorite history? This cannot be undone."
            }
            "写入剪贴板失败" => "Failed to write to clipboard",
            "已复制" => "Copied",
            "复制失败" => "Copy failed",
            "已保存" => "Saved",
            "不支持的快捷键" => "Unsupported shortcut",
            "热键已更新" => "Hotkey updated",
            "已清空" => "Cleared",
            "备注已保存" => "Note saved",
            "(空)" => "(empty)",
            _ => zh,
        }
        .to_string()
    } else if lang == "zh-TW" {
        match zh {
            "已收藏，不能删除。" => "已收藏，不能刪除。",
            "确定要删除这条记录吗？此操作无法恢复。" => {
                "確定要刪除這筆記錄嗎？此操作無法復原。"
            }
            "确定要删除选中的 {} 条记录吗？此操作无法恢复。" => {
                "確定要刪除選中的 {} 筆記錄嗎？此操作無法復原。"
            }
            "确定要清空所有非收藏的历史记录吗？此操作无法恢复。" => {
                "確定要清空所有非收藏的歷史記錄嗎？此操作無法復原。"
            }
            "写入剪贴板失败" => "寫入剪貼簿失敗",
            "已复制" => "已複製",
            "复制失败" => "複製失敗",
            "已保存" => "已儲存",
            "不支持的快捷键" => "不支援的快速鍵",
            "热键已更新" => "快速鍵已更新",
            "已清空" => "已清空",
            "备注已保存" => "備註已儲存",
            "(空)" => "(空)",
            _ => zh,
        }
        .to_string()
    } else {
        zh.to_string()
    }
}

pub fn delete_confirm(lang: &str, count: usize) -> String {
    if count <= 1 {
        tr(lang, "确定要删除这条记录吗？此操作无法恢复。")
    } else if lang == "en" {
        format!("Delete the {count} selected records? This cannot be undone.")
    } else if lang == "zh-TW" {
        format!("確定要刪除選中的 {count} 筆記錄嗎？此操作無法復原。")
    } else {
        format!("确定要删除选中的 {count} 条记录吗？此操作无法恢复。")
    }
}

pub fn export_ok(lang: &str, path: &str) -> String {
    match lang {
        "en" => format!("Exported to {path}"),
        "zh-TW" => format!("已匯出到 {path}"),
        _ => format!("已导出到 {path}"),
    }
}
pub fn export_err(lang: &str, err: &str) -> String {
    match lang {
        "en" => format!("Export failed: {err}"),
        "zh-TW" => format!("匯出失敗: {err}"),
        _ => format!("导出失败: {err}"),
    }
}
pub fn save_image_ok(lang: &str, path: &str) -> String {
    match lang {
        "en" => format!("Saved to {path}"),
        "zh-TW" => format!("已儲存到 {path}"),
        _ => format!("已保存到 {path}"),
    }
}
pub fn save_image_err(lang: &str, err: &str) -> String {
    match lang {
        "en" => format!("Save failed: {err}"),
        "zh-TW" => format!("儲存失敗: {err}"),
        _ => format!("保存失败: {err}"),
    }
}
pub fn image_detail(lang: &str, bytes: usize) -> String {
    match lang {
        "en" => format!("[Image] {bytes} bytes"),
        "zh-TW" => format!("[圖片] {bytes} 位元組"),
        _ => format!("[图片] {bytes} 字节"),
    }
}

pub fn type_label(lang: &str, kind: &str) -> String {
    let en = lang == "en";
    let tw = lang == "zh-TW";
    match kind {
        "text" => {
            if en {
                "Plain text"
            } else if tw {
                "純文字"
            } else {
                "纯文本"
            }
        }
        "image" => {
            if en {
                "Image"
            } else if tw {
                "圖片"
            } else {
                "图片"
            }
        }
        "link" => {
            if en {
                "Link"
            } else if tw {
                "連結"
            } else {
                "链接"
            }
        }
        "code" => {
            if en {
                "Code"
            } else if tw {
                "程式碼"
            } else {
                "代码"
            }
        }
        "file" => {
            if en {
                "File"
            } else if tw {
                "檔案"
            } else {
                "文件"
            }
        }
        _ => {
            if en {
                "Text"
            } else if tw {
                "文字"
            } else {
                "文本"
            }
        }
    }
    .to_string()
}

pub fn char_count(lang: &str, n: i64) -> String {
    match lang {
        "en" => format!("{n} chars"),
        "zh-TW" => format!("{n} 個字元"),
        _ => format!("{n} 个字符"),
    }
}
pub fn file_count(lang: &str, n: i64) -> String {
    match lang {
        "en" => format!("{n} files"),
        "zh-TW" => format!("{n} 個檔案"),
        _ => format!("{n} 个文件"),
    }
}
pub fn time_ago(lang: &str, secs: i64, date: &str) -> String {
    if secs < 60 {
        match lang {
            "en" => format!("{}s ago", secs.max(0)),
            "zh-TW" => format!("{}s 前", secs.max(0)),
            _ => format!("{}s 前", secs.max(0)),
        }
    } else if secs < 3600 {
        match lang {
            "en" => format!("{}m ago", secs / 60),
            "zh-TW" => format!("{}m 前", secs / 60),
            _ => format!("{}m 前", secs / 60),
        }
    } else if secs < 86400 {
        match lang {
            "en" => format!("{}h ago", secs / 3600),
            "zh-TW" => format!("{}h 前", secs / 3600),
            _ => format!("{}h 前", secs / 3600),
        }
    } else {
        date.to_string()
    }
}

pub fn emoji_cat(lang: &str, idx: usize, zh: &str) -> String {
    if lang == "en" {
        return [
            "All", "People", "Nature", "Food", "Activity", "Places", "Objects", "Symbols", "Flags",
        ]
        .get(idx)
        .copied()
        .unwrap_or(zh)
        .to_string();
    }
    if lang == "zh-TW" {
        return [
            "全部", "人物", "自然", "食物", "活動", "地點", "物品", "符號", "旗幟",
        ]
        .get(idx)
        .copied()
        .unwrap_or(zh)
        .to_string();
    }
    zh.to_string()
}

pub fn diag_ok(lang: &str, path: &str) -> String {
    match lang {
        "en" => format!("Diagnostics exported to {path}"),
        "zh-TW" => format!("已匯出診斷包到 {path}"),
        _ => format!("已导出诊断包到 {path}"),
    }
}
pub fn diag_err(lang: &str, err: &str) -> String {
    match lang {
        "en" => format!("Failed to export diagnostics: {err}"),
        "zh-TW" => format!("匯出診斷包失敗: {err}"),
        _ => format!("导出诊断包失败: {err}"),
    }
}

pub fn update_available(lang: &str, version: &str) -> String {
    match lang {
        "en" => format!("Update available: {version}"),
        "zh-TW" => format!("發現新版本 {version}"),
        _ => format!("发现新版本 {version}"),
    }
}
pub fn update_up_to_date(lang: &str) -> String {
    match lang {
        "en" => "You are up to date".to_string(),
        "zh-TW" => "已是最佳版本".to_string(),
        _ => "已是最新版本".to_string(),
    }
}
pub fn update_failed(lang: &str) -> String {
    match lang {
        "en" => "Update check failed".to_string(),
        "zh-TW" => "檢查更新失敗".to_string(),
        _ => "检查更新失败".to_string(),
    }
}
