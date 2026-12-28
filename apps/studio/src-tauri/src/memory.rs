use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    project: PathBuf,
    port: u16,
    user_id: String,
    tenant_id: String,
    namespace: String,
    api_key: Option<String>,
    #[serde(default)]
    allow_write: bool,
}

pub fn load(project: &Path) -> Option<Result<Connection, String>> {
    let file = PathBuf::from(std::env::var_os("KM0_TERRACEMEM")?);
    Some((|| {
        if !file.is_absolute() {
            return Err("请使用绝对路径指定 TerraceMem 配置".into());
        }
        let bytes = std::fs::read(file).map_err(|_| "无法读取 TerraceMem 配置")?;
        let c: Connection =
            serde_json::from_slice(&bytes).map_err(|_| "TerraceMem 配置格式错误")?;
        if !c.project.is_absolute()
            || c.project.canonicalize().ok().as_deref() != Some(project)
            || c.port == 0
            || [&c.user_id, &c.namespace, &c.tenant_id]
                .iter()
                .any(|s| s.trim().is_empty())
        {
            return Err("请检查 TerraceMem 项目路径、端口和记忆范围".into());
        }
        Ok(c)
    })())
}

impl Connection {
    fn excerpts(&self, data: Value) -> Result<Vec<String>, String> {
        let mut result = vec![];
        for (list, key, field) in [
            ("semantic_memories", "memory", "fact_text"),
            ("episodic_memories", "episode", "summary"),
        ] {
            for row in data[list]
                .as_array()
                .ok_or("记忆响应格式错误")?
                .iter()
                .take(5)
            {
                let item = &row[key];
                if item["tenant_id"] != self.tenant_id
                    || item["user_id"] != self.user_id
                    || item["namespace"] != self.namespace
                {
                    return Err("记忆范围不匹配，已拒绝显示".into());
                }
                if !item["invalidated_at"].is_null() || !item["valid_to"].is_null() {
                    continue;
                }
                let s = item[field].as_str().ok_or("记忆正文缺失")?.trim();
                if !s.is_empty() && s.chars().count() <= 2000 && !result.iter().any(|x| x == s) {
                    result.push(s.to_owned());
                }
            }
        }
        Ok(result)
    }

    async fn search(&self, query: &str) -> Result<Vec<String>, String> {
        if query.is_empty() || query.chars().count() > 256 {
            return Err("检索词长度应在 1–256 字之间".into());
        }
        let data = self
            .post("recall", json!({"query":query,"limit":5}), 10)
            .await?;
        self.excerpts(data)
    }

    pub fn destination(&self) -> Option<String> {
        self.allow_write.then(|| {
            format!(
                "127.0.0.1:{} · 租户 {} · 用户 {} · 空间 {}",
                self.port, self.tenant_id, self.user_id, self.namespace
            )
        })
    }

    async fn commit(&self, content: &str) -> Result<String, String> {
        if !self.allow_write {
            return Err("当前配置仅允许检索".into());
        }
        if content.is_empty() || content.chars().count() > 2000 {
            return Err("正文长度应在 1–2000 字之间".into());
        }
        let data = self
            .post(
                "commit",
                json!({"content":content,"role":"user","sync_extract":true}),
                60,
            )
            .await
            .map_err(|e| format!("{e}。未确认写入结果，请先在 TerraceMem 核对，避免重复提交。"))?;
        self.receipt(&data)
    }

    fn receipt(&self, data: &Value) -> Result<String, String> {
        let invalid = "无法核实写入回执，请在 TerraceMem 核对后再操作";
        let id = data["message_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(invalid)?;
        let episode = &data["episode"];
        if episode.is_null() {
            return Ok(format!("消息已接收，尚未确认长期归档 · {id}"));
        }
        if episode["tenant_id"] != self.tenant_id
            || episode["namespace"] != self.namespace
            || episode["user_id"] != self.user_id
            || episode["session_id"] != data["session_id"]
            || !data["session_id"].is_string()
            || !episode["id"].is_string()
        {
            return Err(invalid.into());
        }
        let pending = data["audits"]
            .as_array()
            .ok_or(invalid)?
            .iter()
            .filter(|a| a["conflict_id"].is_string())
            .count();
        Ok(if pending > 0 {
            format!("已归档，另有 {pending} 项冲突待在 TerraceMem 审核 · {id}")
        } else {
            format!("已归档为事件记忆 · {id}")
        })
    }

    async fn post(
        &self,
        endpoint: &str,
        mut payload: Value,
        seconds: u64,
    ) -> Result<Value, String> {
        payload["tenant_id"] = json!(self.tenant_id);
        payload["user_id"] = json!(self.user_id);
        payload["namespace"] = json!(self.namespace);
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(seconds))
            .build()
            .map_err(|_| "无法初始化记忆请求")?;
        let mut request = client
            .post(format!(
                "http://127.0.0.1:{}/api/v1/memory/{endpoint}",
                self.port
            ))
            .header("Content-Type", "application/json")
            .body(payload.to_string());
        if let Some(key) = &self.api_key {
            request = request.header("X-API-Key", key)
        }
        let mut response = request
            .send()
            .await
            .map_err(|_| "无法连接本机 TerraceMem，请检查服务和端口")?;
        if !response.status().is_success() {
            return Err(format!("记忆请求失败（{}）", response.status()));
        }
        let mut body = vec![];
        while let Some(chunk) = response.chunk().await.map_err(|_| "记忆响应中断")? {
            if body.len() + chunk.len() > 262144 {
                return Err("记忆响应过大".into());
            }
            body.extend_from_slice(&chunk)
        }
        serde_json::from_slice(&body).map_err(|_| "记忆响应不是 JSON".into())
    }
}

#[tauri::command]
pub async fn recall(
    desktop: tauri::State<'_, super::Desktop>,
    query: String,
) -> Result<Vec<String>, String> {
    desktop
        .memory
        .as_ref()
        .ok_or("未启用 TerraceMem")?
        .as_ref()
        .map_err(Clone::clone)?
        .search(query.trim())
        .await
}

#[tauri::command]
pub async fn commit_memory(
    desktop: tauri::State<'_, super::Desktop>,
    content: String,
) -> Result<String, String> {
    desktop
        .memory
        .as_ref()
        .ok_or("未启用 TerraceMem")?
        .as_ref()
        .map_err(Clone::clone)?
        .commit(content.trim())
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope_and_validity() {
        let c: Connection = serde_json::from_value(
            json!({"project":"/tmp","port":8000,"tenant_id":"t","user_id":"u","namespace":"n"}),
        )
        .unwrap();
        let mut reply = json!({"semantic_memories":[{"memory":{"tenant_id":"t","user_id":"u","namespace":"n","fact_text":"a"}}],"episodic_memories":[{"episode":{"tenant_id":"t","user_id":"u","namespace":"n","summary":"b"}}]});
        assert_eq!(c.excerpts(reply.clone()).unwrap(), ["a", "b"]);
        reply["semantic_memories"][0]["memory"]["invalidated_at"] = json!("yesterday");
        assert_eq!(c.excerpts(reply.clone()).unwrap(), ["b"]);
        for key in ["tenant_id", "user_id", "namespace"] {
            let mut other = reply.clone();
            other["episodic_memories"][0]["episode"][key] = json!("other");
            assert!(c.excerpts(other).is_err());
        }
    }
    #[test]
    fn loopback_contract() {
        for write in [false, true] {
            check_request(write)
        }
    }
    fn check_request(write: bool) {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let c:Connection=serde_json::from_value(json!({"project":"/tmp","port":listener.local_addr().unwrap().port(),"tenant_id":"t","user_id":"u","namespace":"n","api_key":"fixture","allow_write":write})).unwrap();
        let service = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let headers = reader
                .by_ref()
                .lines()
                .map(Result::unwrap)
                .take_while(|l| !l.is_empty())
                .collect::<Vec<_>>();
            assert_eq!(
                headers[0],
                if write {
                    "POST /api/v1/memory/commit HTTP/1.1"
                } else {
                    "POST /api/v1/memory/recall HTTP/1.1"
                }
            );
            assert!(
                headers
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case("x-api-key: fixture"))
            );
            let size = headers
                .iter()
                .find_map(|s| {
                    s.to_lowercase()
                        .strip_prefix("content-length: ")?
                        .parse::<usize>()
                        .ok()
                })
                .unwrap();
            let mut payload = vec![0; size];
            reader.read_exact(&mut payload).unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&payload).unwrap(),
                if write {
                    json!({"tenant_id":"t","user_id":"u","namespace":"n","content":"笔记","role":"user","sync_extract":true})
                } else {
                    json!({"tenant_id":"t","user_id":"u","namespace":"n","query":"主题","limit":5})
                }
            );
            let body=if write {json!({"session_id":"s","message_id":"m","episode":{"id":"e","session_id":"s","tenant_id":"t","user_id":"u","namespace":"n"},"audits":[]})}else{json!({"semantic_memories":[],"episodic_memories":[{"episode":{"tenant_id":"t","user_id":"u","namespace":"n","summary":"记录"}}]})}.to_string();
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        });
        if write {
            assert_eq!(
                tauri::async_runtime::block_on(c.commit("笔记")).unwrap(),
                "已归档为事件记忆 · m"
            );
            service.join().unwrap();
            return;
        }
        assert!(tauri::async_runtime::block_on(c.commit("笔记")).is_err());
        let result = tauri::async_runtime::block_on(c.search("主题"));
        service.join().unwrap();
        assert_eq!(result.unwrap(), ["记录"]);
    }
    #[test]
    fn receipt_checks_scope_and_conflict() {
        let c:Connection=serde_json::from_value(json!({"project":"/tmp","port":8000,"tenant_id":"t","user_id":"u","namespace":"n","allow_write":true})).unwrap();
        let mut data = json!({"message_id":"m","session_id":"s","episode":null});
        assert!(c.receipt(&data).unwrap().contains("尚未确认"));
        data["episode"] =
            json!({"session_id":"s","id":"e","tenant_id":"t","user_id":"u","namespace":"n"});
        data["audits"] = json!([{"conflict_id":null},{"conflict_id":"c"}]);
        assert!(c.receipt(&data).unwrap().contains("1 项冲突"));
        data["episode"]["namespace"] = json!("wrong");
        assert!(c.receipt(&data).is_err());
        assert!(c.receipt(&json!({})).is_err());
    }
}
