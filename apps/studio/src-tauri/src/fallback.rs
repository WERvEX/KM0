//! User-confirmed question-only fallback through a project-bound local gateway.
use super::Desktop;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gateway {
    project: PathBuf,
    port: u16,
    model: String,
    api_key: Option<String>,
}
pub fn load(project: &Path) -> Option<Result<Gateway, String>> {
    let file = PathBuf::from(std::env::var_os("KM0_FALLBACK")?);
    Some((|| {
        if !file.is_absolute() {
            return Err("KM0_FALLBACK 必须是绝对路径".into());
        }
        let g: Gateway =
            serde_json::from_slice(&std::fs::read(file).map_err(|_| "无法读取 API 兜底配置")?)
                .map_err(|_| "API 兜底配置格式错误")?;
        if !g.project.is_absolute()
            || g.project.canonicalize().ok().as_deref() != Some(project)
            || g.port == 0
            || g.model.is_empty()
            || g.model.len() > 128
            || g.model.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err("API 兜底已禁用，请核对项目、端口和模型".into());
        }
        Ok(g)
    })())
}
impl Gateway {
    #[cfg(all(test, target_os = "linux"))]
    pub fn fixture(project: &Path, port: u16) -> Self {
        Self {
            project: project.to_owned(),
            port,
            model: "backup".into(),
            api_key: None,
        }
    }
    pub fn label(&self) -> String {
        format!("{} · 127.0.0.1:{}", self.model, self.port)
    }
    async fn ask(&self, question: &str) -> Result<String, String> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(90))
            .build()
            .map_err(|_| "无法创建 API 请求")?;
        let mut post=client.post(format!("http://127.0.0.1:{}/v1/chat/completions",self.port))
            .header("Content-Type","application/json")
            .body(json!({"model":self.model,"stream":false,"messages":[{"role":"user","content":question}]}).to_string());
        if let Some(key) = &self.api_key {
            post = post.bearer_auth(key);
        }
        let mut response = post
            .send()
            .await
            .map_err(|_| "无法连接本机 API 网关或请求超时")?;
        if !response.status().is_success() {
            return Err(format!("API 请求失败（{}）", response.status().as_u16()));
        }
        let mut body = vec![];
        while let Some(chunk) = response.chunk().await.map_err(|_| "API 响应中断")? {
            if body.len() + chunk.len() > 2 * 1024 * 1024 {
                return Err("API 响应过大".into());
            }
            body.extend_from_slice(&chunk);
        }
        let data: Value = serde_json::from_slice(&body).map_err(|_| "API 响应格式错误")?;
        data["choices"][0]["message"]["content"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .ok_or_else(|| "API 没有返回文本".into())
    }
}

#[tauri::command]
pub async fn fallback_answer(
    desktop: tauri::State<'_, Desktop>,
    id: String,
    question: String,
) -> Result<String, String> {
    let Some(Ok(gateway)) = &desktop.gateway else {
        return Err("未启用 API 兜底".into());
    };
    let flag = Arc::new(AtomicBool::new(false));
    {
        let mut active = desktop.active.lock().unwrap();
        if active.is_some() {
            return Err("已有任务正在运行".into());
        }
        let mut failed = desktop.failed_question.lock().unwrap();
        if failed.as_ref() != Some(&(id.clone(), question.clone())) {
            return Err("仅可重试最近失败的本机问答".into());
        }
        failed.take();
        *active = Some((id, flag.clone()));
    }
    let mut request = std::pin::pin!(gateway.ask(&question));
    let result = loop {
        if flag.load(Ordering::Acquire) {
            break Err("已停止等待，网关仍可能计费".into());
        }
        if let Ok(result) = tokio::time::timeout(Duration::from_millis(120), &mut request).await {
            break result;
        }
    };
    *desktop.active.lock().unwrap() = None;
    result
}
