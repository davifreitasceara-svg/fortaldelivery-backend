use axum::{
    extract::{Path, State},
    routing::{get, post},
    Json, Router,
};
use chrono::Local;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, MySqlPool};

use crate::{
    auth::Claims,
    error::{ApiResult, AppError},
    state::AppState,
};

pub fn admin_router() -> Router<AppState> {
    Router::new()
        .route("/chatbot/config", get(get_config).put(save_config))
        .route("/chatbot/qrcode", post(get_evolution_qrcode))
        .route("/chatbot/status", get(get_evolution_status))
        .route("/chatbot/test-send", post(test_send))
        .route("/chatbot/simulate", post(simulate_chat))
}

pub fn public_router() -> Router<AppState> {
    Router::new().route("/chatbot/webhook/{cliente_id}", post(handle_webhook))
}

pub async fn ensure_chatbot_tables(db: &MySqlPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_chatbot_config (
            cliente_id INT PRIMARY KEY,
            enabled TINYINT(1) NOT NULL DEFAULT 0,
            provider VARCHAR(30) NOT NULL DEFAULT 'evolution',
            api_url VARCHAR(500) NOT NULL DEFAULT '',
            instance_name VARCHAR(120) NOT NULL DEFAULT '',
            api_token VARCHAR(500) NOT NULL DEFAULT '',
            client_token VARCHAR(255) NOT NULL DEFAULT '',
            public_base_url VARCHAR(255) NOT NULL DEFAULT 'http://localhost:5173',
            auto_reply_enabled TINYINT(1) NOT NULL DEFAULT 1,
            notify_on_placed TINYINT(1) NOT NULL DEFAULT 1,
            notify_on_prep TINYINT(1) NOT NULL DEFAULT 1,
            notify_on_delivery TINYINT(1) NOT NULL DEFAULT 1,
            notify_on_finished TINYINT(1) NOT NULL DEFAULT 0,
            notify_on_canceled TINYINT(1) NOT NULL DEFAULT 1,
            welcome_message TEXT NULL,
            closed_message TEXT NULL,
            msg_placed TEXT NULL,
            msg_prep TEXT NULL,
            msg_delivery TEXT NULL,
            msg_ready_pickup TEXT NULL,
            msg_finished TEXT NULL,
            msg_canceled TEXT NULL,
            updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await?;

    let _ = sqlx::query(
        "ALTER TABLE deliv_chatbot_config ADD COLUMN IF NOT EXISTS msg_finished TEXT NULL",
    )
    .execute(db)
    .await;

    let _ = sqlx::query(
        "ALTER TABLE deliv_chatbot_config ADD COLUMN IF NOT EXISTS welcome_cooldown_minutes INT NOT NULL DEFAULT 240",
    )
    .execute(db)
    .await;

    let _ = sqlx::query(
        "ALTER TABLE deliv_chatbot_config ADD COLUMN IF NOT EXISTS ai_enabled TINYINT(1) NOT NULL DEFAULT 0",
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        "ALTER TABLE deliv_chatbot_config ADD COLUMN IF NOT EXISTS ai_provider VARCHAR(30) NOT NULL DEFAULT 'gemini'",
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        "ALTER TABLE deliv_chatbot_config ADD COLUMN IF NOT EXISTS ai_model VARCHAR(80) NOT NULL DEFAULT 'gemini-2.5-flash'",
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        "ALTER TABLE deliv_chatbot_config ADD COLUMN IF NOT EXISTS ai_api_key VARCHAR(500) NOT NULL DEFAULT ''",
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        "ALTER TABLE deliv_chatbot_config ADD COLUMN IF NOT EXISTS ai_instructions TEXT NULL",
    )
    .execute(db)
    .await;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_chatbot_logs (
            id INT AUTO_INCREMENT PRIMARY KEY,
            cliente_id INT NOT NULL,
            direction VARCHAR(10) NOT NULL DEFAULT 'out',
            phone VARCHAR(40) NOT NULL DEFAULT '',
            message TEXT NOT NULL,
            status VARCHAR(30) NOT NULL DEFAULT 'sent',
            created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            KEY idx_chatbot_logs_cliente (cliente_id, created_at)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await?;

    Ok(())
}

fn default_welcome() -> String {
    "Olá! 👋 Bem-vindo(a) à *{loja}*!\n\nEscolha uma opção abaixo:\n1️⃣ Fazer pedido (ver cardápio)\n2️⃣ Como está meu pedido (status / entrega)\n3️⃣ Horário, endereço e pagamento\n4️⃣ Falar com um atendente\n\nOu acesse direto nosso cardápio:\n{cardapio}".to_string()
}

fn default_closed() -> String {
    "Olá! No momento a *{loja}* está fechada. 🕒\nNosso horário: {horario}\n\nVocê ainda pode conferir nosso cardápio aqui:\n{cardapio}".to_string()
}

fn default_msg_placed() -> String {
    "Olá, {cliente}! 🎉 Recebemos o seu pedido *#{pedido}* no valor de *{total}*!\nAcompanhe em tempo real:\n{link}".to_string()
}

fn default_msg_prep() -> String {
    "Olá, {cliente}! 👨‍🍳 Seu pedido *#{pedido}* já entrou em preparo na cozinha!\nAcompanhe aqui:\n{link}".to_string()
}

fn default_msg_delivery() -> String {
    "Olá, {cliente}! 🛵 Seu pedido *#{pedido}* saiu para entrega (em rota)! Fique atento ao portão.\nAcompanhe em tempo real:\n{link}".to_string()
}

fn default_msg_ready_pickup() -> String {
    "Olá, {cliente}! 🏪 Seu pedido *#{pedido}* já está *pronto para retirada no balcão*!".to_string()
}

fn default_msg_finished() -> String {
    "Olá, {cliente}! ✅ Seu pedido *#{pedido}* foi *entregue / finalizado*! Obrigado por pedir na *{loja}*. Bom apetite! 😋".to_string()
}

fn default_ai_instructions() -> String {
    "Você é o atendente virtual oficial do restaurante no WhatsApp. Seja simpático, educado, natural e direto (mensagens curtas no estilo WhatsApp, sem textão). Responda dúvidas sobre cardápio, preços, sabores, horário, endereço, formas de pagamento e acompanhamento de pedidos usando APENAS os dados reais informados no contexto. Nunca invente produtos ou preços que não estão no cardápio. Quando o cliente quiser fazer um pedido, envie o link oficial do cardápio online para ele finalizar rapidinho.".to_string()
}

fn default_msg_canceled() -> String {
    "Olá, {cliente}. ❌ Infelizmente o pedido *#{pedido}* foi cancelado. Qualquer dúvida, fale conosco por aqui.".to_string()
}

#[derive(FromRow, Clone)]
struct ChatbotConfigRow {
    enabled: i8,
    provider: String,
    api_url: String,
    instance_name: String,
    api_token: String,
    client_token: String,
    public_base_url: String,
    auto_reply_enabled: i8,
    notify_on_placed: i8,
    notify_on_prep: i8,
    notify_on_delivery: i8,
    notify_on_finished: i8,
    notify_on_canceled: i8,
    welcome_cooldown_minutes: i32,
    ai_enabled: i8,
    ai_provider: String,
    ai_model: String,
    ai_api_key: String,
    ai_instructions: Option<String>,
    welcome_message: Option<String>,
    closed_message: Option<String>,
    msg_placed: Option<String>,
    msg_prep: Option<String>,
    msg_delivery: Option<String>,
    msg_ready_pickup: Option<String>,
    msg_finished: Option<String>,
    msg_canceled: Option<String>,
}

#[derive(FromRow, Serialize)]
struct ChatbotLogDto {
    id: i32,
    direction: String,
    phone: String,
    message: String,
    status: String,
    created_at: String,
}

#[derive(Serialize)]
struct ChatbotConfigResponse {
    cliente_id: i32,
    store_whatsapp: String,
    enabled: bool,
    provider: String,
    api_url: String,
    instance_name: String,
    has_api_token: bool,
    has_client_token: bool,
    public_base_url: String,
    auto_reply_enabled: bool,
    notify_on_placed: bool,
    notify_on_prep: bool,
    notify_on_delivery: bool,
    notify_on_finished: bool,
    notify_on_canceled: bool,
    welcome_cooldown_minutes: i32,
    ai_enabled: bool,
    ai_provider: String,
    ai_model: String,
    has_ai_api_key: bool,
    ai_instructions: String,
    welcome_message: String,
    closed_message: String,
    msg_placed: String,
    msg_prep: String,
    msg_delivery: String,
    msg_ready_pickup: String,
    msg_finished: String,
    msg_canceled: String,
    webhook_path: String,
    logs: Vec<ChatbotLogDto>,
}

#[derive(Deserialize)]
struct SaveChatbotPayload {
    store_whatsapp: Option<String>,
    enabled: Option<bool>,
    provider: Option<String>,
    api_url: Option<String>,
    instance_name: Option<String>,
    api_token: Option<String>,
    client_token: Option<String>,
    public_base_url: Option<String>,
    auto_reply_enabled: Option<bool>,
    notify_on_placed: Option<bool>,
    notify_on_prep: Option<bool>,
    notify_on_delivery: Option<bool>,
    notify_on_finished: Option<bool>,
    notify_on_canceled: Option<bool>,
    welcome_cooldown_minutes: Option<i32>,
    ai_enabled: Option<bool>,
    ai_provider: Option<String>,
    ai_model: Option<String>,
    ai_api_key: Option<String>,
    ai_instructions: Option<String>,
    welcome_message: Option<String>,
    closed_message: Option<String>,
    msg_placed: Option<String>,
    msg_prep: Option<String>,
    msg_delivery: Option<String>,
    msg_ready_pickup: Option<String>,
    msg_finished: Option<String>,
    msg_canceled: Option<String>,
}

#[derive(Deserialize)]
struct TestSendPayload {
    phone: String,
    message: Option<String>,
}

#[derive(Deserialize)]
struct SimulateChatPayload {
    message: String,
    phone: Option<String>,
}

fn build_http() -> Client {
    Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .unwrap_or_else(|_| Client::new())
}

async fn load_chatbot_row(
    db: &MySqlPool,
    cliente_id: i32,
) -> Result<Option<ChatbotConfigRow>, sqlx::Error> {
    ensure_chatbot_tables(db).await?;
    sqlx::query_as::<_, ChatbotConfigRow>(
        r#"
        SELECT CAST(enabled AS SIGNED) AS enabled,
               provider, api_url, instance_name, api_token, client_token, public_base_url,
               CAST(auto_reply_enabled AS SIGNED) AS auto_reply_enabled,
               CAST(notify_on_placed AS SIGNED) AS notify_on_placed,
               CAST(notify_on_prep AS SIGNED) AS notify_on_prep,
               CAST(notify_on_delivery AS SIGNED) AS notify_on_delivery,
               CAST(notify_on_finished AS SIGNED) AS notify_on_finished,
               CAST(notify_on_canceled AS SIGNED) AS notify_on_canceled,
               COALESCE(welcome_cooldown_minutes, 240) AS welcome_cooldown_minutes,
               CAST(COALESCE(ai_enabled, 0) AS SIGNED) AS ai_enabled,
               COALESCE(ai_provider, 'gemini') AS ai_provider,
               COALESCE(ai_model, 'gemini-2.5-flash') AS ai_model,
               COALESCE(ai_api_key, '') AS ai_api_key,
               ai_instructions,
               welcome_message, closed_message,
               msg_placed, msg_prep, msg_delivery, msg_ready_pickup, msg_finished, msg_canceled
        FROM deliv_chatbot_config
        WHERE cliente_id = ?
        LIMIT 1
        "#,
    )
    .bind(cliente_id)
    .fetch_optional(db)
    .await
}

async fn log_message(
    db: &MySqlPool,
    cliente_id: i32,
    direction: &str,
    phone: &str,
    message: &str,
    status: &str,
) {
    let _ = sqlx::query(
        "INSERT INTO deliv_chatbot_logs (cliente_id, direction, phone, message, status) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(cliente_id)
    .bind(direction)
    .bind(phone)
    .bind(message)
    .bind(status)
    .execute(db)
    .await;
}

async fn get_config(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<ChatbotConfigResponse>> {
    let row = load_chatbot_row(&state.db, claims.cliente_id).await?;
    let logs: Vec<ChatbotLogDto> = sqlx::query_as(
        r#"
        SELECT id, direction, phone, message, status,
               DATE_FORMAT(created_at, '%d/%m %H:%i') AS created_at
        FROM deliv_chatbot_logs
        WHERE cliente_id = ?
        ORDER BY id DESC
        LIMIT 25
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let store_whatsapp: String = sqlx::query_scalar(
        "SELECT COALESCE(whatsapp, '') FROM deliv_cliente WHERE id = ? LIMIT 1",
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .unwrap_or_default();

    let webhook_path = format!("/api/public/chatbot/webhook/{}", claims.cliente_id);

    if let Some(r) = row {
        Ok(Json(ChatbotConfigResponse {
            cliente_id: claims.cliente_id,
            store_whatsapp,
            enabled: r.enabled == 1,
            provider: r.provider,
            api_url: r.api_url,
            instance_name: r.instance_name,
            has_api_token: !r.api_token.trim().is_empty(),
            has_client_token: !r.client_token.trim().is_empty(),
            public_base_url: r.public_base_url,
            auto_reply_enabled: r.auto_reply_enabled == 1,
            notify_on_placed: r.notify_on_placed == 1,
            notify_on_prep: r.notify_on_prep == 1,
            notify_on_delivery: r.notify_on_delivery == 1,
            notify_on_finished: r.notify_on_finished == 1,
            notify_on_canceled: r.notify_on_canceled == 1,
            welcome_cooldown_minutes: r.welcome_cooldown_minutes,
            ai_enabled: r.ai_enabled == 1,
            ai_provider: if r.ai_provider.trim().is_empty() {
                "gemini".to_string()
            } else {
                r.ai_provider
            },
            ai_model: if r.ai_model.trim().is_empty() {
                "gemini-2.5-flash".to_string()
            } else {
                r.ai_model
            },
            has_ai_api_key: !r.ai_api_key.trim().is_empty(),
            ai_instructions: r
                .ai_instructions
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(default_ai_instructions),
            welcome_message: r
                .welcome_message
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(default_welcome),
            closed_message: r
                .closed_message
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(default_closed),
            msg_placed: r
                .msg_placed
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(default_msg_placed),
            msg_prep: r
                .msg_prep
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(default_msg_prep),
            msg_delivery: r
                .msg_delivery
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(default_msg_delivery),
            msg_ready_pickup: r
                .msg_ready_pickup
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(default_msg_ready_pickup),
            msg_finished: r
                .msg_finished
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(default_msg_finished),
            msg_canceled: r
                .msg_canceled
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(default_msg_canceled),
            webhook_path,
            logs,
        }))
    } else {
        Ok(Json(ChatbotConfigResponse {
            cliente_id: claims.cliente_id,
            store_whatsapp,
            enabled: false,
            provider: "evolution".to_string(),
            api_url: String::new(),
            instance_name: String::new(),
            has_api_token: false,
            has_client_token: false,
            public_base_url: "http://localhost:5173".to_string(),
            auto_reply_enabled: true,
            notify_on_placed: true,
            notify_on_prep: true,
            notify_on_delivery: true,
            notify_on_finished: true,
            notify_on_canceled: true,
            welcome_cooldown_minutes: 240,
            ai_enabled: false,
            ai_provider: "gemini".to_string(),
            ai_model: "gemini-2.5-flash".to_string(),
            has_ai_api_key: false,
            ai_instructions: default_ai_instructions(),
            welcome_message: default_welcome(),
            closed_message: default_closed(),
            msg_placed: default_msg_placed(),
            msg_prep: default_msg_prep(),
            msg_delivery: default_msg_delivery(),
            msg_ready_pickup: default_msg_ready_pickup(),
            msg_finished: default_msg_finished(),
            msg_canceled: default_msg_canceled(),
            webhook_path,
            logs,
        }))
    }
}

async fn save_config(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<SaveChatbotPayload>,
) -> ApiResult<Json<Value>> {
    ensure_chatbot_tables(&state.db).await?;
    if let Some(ref wa) = p.store_whatsapp {
        let trimmed = wa.trim();
        let _ = sqlx::query("UPDATE deliv_cliente SET whatsapp = ? WHERE id = ?")
            .bind(trimmed)
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await;
    }
    let existing = load_chatbot_row(&state.db, claims.cliente_id).await?;

    let enabled = p
        .enabled
        .map(|b| if b { 1i8 } else { 0i8 })
        .unwrap_or_else(|| existing.as_ref().map(|r| r.enabled).unwrap_or(0));
    let provider = match p.provider.as_deref() {
        Some("zapi") => "zapi".to_string(),
        Some("meta_cloud") => "meta_cloud".to_string(),
        Some("evolution") => "evolution".to_string(),
        _ => existing
            .as_ref()
            .map(|r| r.provider.clone())
            .unwrap_or_else(|| "evolution".to_string()),
    };
    let api_url = p
        .api_url
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .unwrap_or_else(|| existing.as_ref().map(|r| r.api_url.clone()).unwrap_or_default());
    let instance_name = p
        .instance_name
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| {
            existing
                .as_ref()
                .map(|r| r.instance_name.clone())
                .unwrap_or_default()
        });
    let in_tok = p.api_token.map(|s| s.trim().to_string()).unwrap_or_default();
    let api_token = if !in_tok.is_empty() {
        in_tok
    } else {
        existing
            .as_ref()
            .map(|r| r.api_token.clone())
            .unwrap_or_default()
    };
    let in_ctok = p
        .client_token
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let client_token = if !in_ctok.is_empty() {
        in_ctok
    } else {
        existing
            .as_ref()
            .map(|r| r.client_token.clone())
            .unwrap_or_default()
    };
    let public_base_url = p
        .public_base_url
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            existing
                .as_ref()
                .map(|r| r.public_base_url.clone())
                .unwrap_or_else(|| "http://localhost:5173".to_string())
        });

    let bflag = |opt: Option<bool>, fallback: i8| {
        opt.map(|b| if b { 1i8 } else { 0i8 }).unwrap_or(fallback)
    };
    let auto_reply_enabled = bflag(
        p.auto_reply_enabled,
        existing.as_ref().map(|r| r.auto_reply_enabled).unwrap_or(1),
    );
    let notify_on_placed = bflag(
        p.notify_on_placed,
        existing.as_ref().map(|r| r.notify_on_placed).unwrap_or(1),
    );
    let notify_on_prep = bflag(
        p.notify_on_prep,
        existing.as_ref().map(|r| r.notify_on_prep).unwrap_or(1),
    );
    let notify_on_delivery = bflag(
        p.notify_on_delivery,
        existing.as_ref().map(|r| r.notify_on_delivery).unwrap_or(1),
    );
    let notify_on_finished = bflag(
        p.notify_on_finished,
        existing.as_ref().map(|r| r.notify_on_finished).unwrap_or(1),
    );
    let notify_on_canceled = bflag(
        p.notify_on_canceled,
        existing.as_ref().map(|r| r.notify_on_canceled).unwrap_or(1),
    );
    let welcome_cooldown_minutes = p
        .welcome_cooldown_minutes
        .unwrap_or_else(|| existing.as_ref().map(|r| r.welcome_cooldown_minutes).unwrap_or(240));
    let ai_enabled = bflag(
        p.ai_enabled,
        existing.as_ref().map(|r| r.ai_enabled).unwrap_or(0),
    );
    let ai_provider = p
        .ai_provider
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            existing
                .as_ref()
                .map(|r| r.ai_provider.clone())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "gemini".to_string())
        });
    let ai_model = p
        .ai_model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            existing
                .as_ref()
                .map(|r| r.ai_model.clone())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "gemini-2.5-flash".to_string())
        });
    let ai_api_key = p
        .ai_api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            existing
                .as_ref()
                .map(|r| r.ai_api_key.clone())
                .unwrap_or_default()
        });
    let pick_str = |opt: Option<String>, ex: Option<String>, def: fn() -> String| {
        opt.or(ex).unwrap_or_else(def)
    };
    let ai_instructions = pick_str(
        p.ai_instructions,
        existing.as_ref().and_then(|r| r.ai_instructions.clone()),
        default_ai_instructions,
    );
    let welcome_message = pick_str(
        p.welcome_message,
        existing.as_ref().and_then(|r| r.welcome_message.clone()),
        default_welcome,
    );
    let closed_message = pick_str(
        p.closed_message,
        existing.as_ref().and_then(|r| r.closed_message.clone()),
        default_closed,
    );
    let msg_placed = pick_str(
        p.msg_placed,
        existing.as_ref().and_then(|r| r.msg_placed.clone()),
        default_msg_placed,
    );
    let msg_prep = pick_str(
        p.msg_prep,
        existing.as_ref().and_then(|r| r.msg_prep.clone()),
        default_msg_prep,
    );
    let msg_delivery = pick_str(
        p.msg_delivery,
        existing.as_ref().and_then(|r| r.msg_delivery.clone()),
        default_msg_delivery,
    );
    let msg_ready_pickup = pick_str(
        p.msg_ready_pickup,
        existing.as_ref().and_then(|r| r.msg_ready_pickup.clone()),
        default_msg_ready_pickup,
    );
    let msg_finished = pick_str(
        p.msg_finished,
        existing.as_ref().and_then(|r| r.msg_finished.clone()),
        default_msg_finished,
    );
    let msg_canceled = pick_str(
        p.msg_canceled,
        existing.as_ref().and_then(|r| r.msg_canceled.clone()),
        default_msg_canceled,
    );

    sqlx::query(
        r#"
        INSERT INTO deliv_chatbot_config
            (cliente_id, enabled, provider, api_url, instance_name, api_token, client_token,
             public_base_url, auto_reply_enabled, notify_on_placed, notify_on_prep,
             notify_on_delivery, notify_on_finished, notify_on_canceled, welcome_cooldown_minutes,
             ai_enabled, ai_provider, ai_model, ai_api_key, ai_instructions,
             welcome_message, closed_message, msg_placed, msg_prep, msg_delivery,
             msg_ready_pickup, msg_finished, msg_canceled)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON DUPLICATE KEY UPDATE
            enabled = VALUES(enabled),
            provider = VALUES(provider),
            api_url = VALUES(api_url),
            instance_name = VALUES(instance_name),
            api_token = VALUES(api_token),
            client_token = VALUES(client_token),
            public_base_url = VALUES(public_base_url),
            auto_reply_enabled = VALUES(auto_reply_enabled),
            notify_on_placed = VALUES(notify_on_placed),
            notify_on_prep = VALUES(notify_on_prep),
            notify_on_delivery = VALUES(notify_on_delivery),
            notify_on_finished = VALUES(notify_on_finished),
            notify_on_canceled = VALUES(notify_on_canceled),
            welcome_cooldown_minutes = VALUES(welcome_cooldown_minutes),
            ai_enabled = VALUES(ai_enabled),
            ai_provider = VALUES(ai_provider),
            ai_model = VALUES(ai_model),
            ai_api_key = VALUES(ai_api_key),
            ai_instructions = VALUES(ai_instructions),
            welcome_message = VALUES(welcome_message),
            closed_message = VALUES(closed_message),
            msg_placed = VALUES(msg_placed),
            msg_prep = VALUES(msg_prep),
            msg_delivery = VALUES(msg_delivery),
            msg_ready_pickup = VALUES(msg_ready_pickup),
            msg_finished = VALUES(msg_finished),
            msg_canceled = VALUES(msg_canceled)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(enabled)
    .bind(&provider)
    .bind(&api_url)
    .bind(&instance_name)
    .bind(&api_token)
    .bind(&client_token)
    .bind(&public_base_url)
    .bind(auto_reply_enabled)
    .bind(notify_on_placed)
    .bind(notify_on_prep)
    .bind(notify_on_delivery)
    .bind(notify_on_finished)
    .bind(notify_on_canceled)
    .bind(welcome_cooldown_minutes)
    .bind(ai_enabled)
    .bind(&ai_provider)
    .bind(&ai_model)
    .bind(&ai_api_key)
    .bind(&ai_instructions)
    .bind(&welcome_message)
    .bind(&closed_message)
    .bind(&msg_placed)
    .bind(&msg_prep)
    .bind(&msg_delivery)
    .bind(&msg_ready_pickup)
    .bind(&msg_finished)
    .bind(&msg_canceled)
    .execute(&state.db)
    .await?;

    Ok(Json(json!({ "ok": true })))
}

fn normalize_wa_number(raw: &str) -> String {
    let mut digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if (digits.len() == 10 || digits.len() == 11) && !digits.starts_with("55") {
        digits = format!("55{digits}");
    }
    digits
}

async fn send_whatsapp_message(
    cfg: &ChatbotConfigRow,
    phone_raw: &str,
    text: &str,
) -> Result<(), String> {
    let phone = normalize_wa_number(phone_raw);
    if phone.len() < 10 {
        return Err("Número de telefone inválido.".to_string());
    }
    if cfg.api_token.trim().is_empty() {
        return Err("API Token do WhatsApp não configurado.".to_string());
    }

    let http = build_http();
    match cfg.provider.as_str() {
        "evolution" => {
            let base_url = if cfg.api_url.trim().starts_with("http") {
                cfg.api_url.trim().trim_end_matches('/')
            } else {
                "http://localhost:8080"
            };
            let inst = if cfg.instance_name.trim().is_empty() {
                "fortal-whatsapp"
            } else {
                cfg.instance_name.trim()
            };
            let url = format!("{base_url}/message/sendText/{inst}");
            let resp = http
                .post(&url)
                .header("apikey", cfg.api_token.trim())
                .json(&json!({
                    "number": phone,
                    "text": text,
                }))
                .send()
                .await
                .map_err(|e| format!("Falha de rede Evolution API: {e}"))?;
            if !resp.status().is_success() {
                let st = resp.status().as_u16();
                let body = resp.text().await.unwrap_or_default();
                return Err(format!("Evolution API ({st}): {body}"));
            }
            Ok(())
        }
        "zapi" => {
            if cfg.instance_name.trim().is_empty() {
                return Err("Informe o Instance ID da Z-API.".to_string());
            }
            let base = if cfg.api_url.trim().is_empty() {
                "https://api.z-api.io"
            } else {
                cfg.api_url.trim_end_matches('/')
            };
            let url = format!(
                "{base}/instances/{}/token/{}/send-text",
                cfg.instance_name.trim(),
                cfg.api_token.trim()
            );
            let mut req = http.post(&url).json(&json!({
                "phone": phone,
                "message": text,
            }));
            if !cfg.client_token.trim().is_empty() {
                req = req.header("Client-Token", cfg.client_token.trim());
            }
            let resp = req
                .send()
                .await
                .map_err(|e| format!("Falha de rede Z-API: {e}"))?;
            if !resp.status().is_success() {
                let st = resp.status().as_u16();
                let body = resp.text().await.unwrap_or_default();
                return Err(format!("Z-API ({st}): {body}"));
            }
            Ok(())
        }
        "meta_cloud" => {
            if cfg.instance_name.trim().is_empty() {
                return Err("Informe o Phone Number ID da Meta WhatsApp Cloud API.".to_string());
            }
            let url = format!(
                "https://graph.facebook.com/v20.0/{}/messages",
                cfg.instance_name.trim()
            );
            let resp = http
                .post(&url)
                .bearer_auth(cfg.api_token.trim())
                .json(&json!({
                    "messaging_product": "whatsapp",
                    "to": phone,
                    "type": "text",
                    "text": { "body": text }
                }))
                .send()
                .await
                .map_err(|e| format!("Falha de rede Meta Cloud API: {e}"))?;
            if !resp.status().is_success() {
                let st = resp.status().as_u16();
                let body = resp.text().await.unwrap_or_default();
                return Err(format!("Meta Cloud API ({st}): {body}"));
            }
            Ok(())
        }
        _ => Err("Provedor WhatsApp desconhecido.".to_string()),
    }
}

async fn get_evolution_status(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Value>> {
    let cfg = load_chatbot_row(&state.db, claims.cliente_id).await?;
    let api_url = cfg
        .as_ref()
        .map(|c| c.api_url.trim().trim_end_matches('/').to_string())
        .filter(|s| s.starts_with("http"))
        .unwrap_or_else(|| "http://localhost:8080".to_string());
    let instance = cfg
        .as_ref()
        .map(|c| c.instance_name.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "fortal-whatsapp".to_string());
    let token = cfg
        .as_ref()
        .map(|c| c.api_token.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "fortal-evo-2026".to_string());

    let http = build_http();
    let url = format!("{api_url}/instance/connectionState/{instance}");
    let resp = http.get(&url).header("apikey", &token).send().await;
    if let Ok(r) = resp {
        if let Ok(v) = r.json::<Value>().await {
            let st = v
                .pointer("/instance/state")
                .or_else(|| v.get("state"))
                .and_then(|x| x.as_str())
                .unwrap_or("close");
            return Ok(Json(json!({
                "ok": true,
                "connected": st == "open",
                "state": st,
            })));
        }
    }
    Ok(Json(json!({ "ok": true, "connected": false, "state": "disconnected" })))
}

async fn get_evolution_qrcode(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Value>> {
    ensure_chatbot_tables(&state.db).await?;
    let cfg = load_chatbot_row(&state.db, claims.cliente_id).await?;
    let api_url = cfg
        .as_ref()
        .map(|c| c.api_url.trim().trim_end_matches('/').to_string())
        .filter(|s| s.starts_with("http"))
        .unwrap_or_else(|| "http://localhost:8080".to_string());
    let instance = cfg
        .as_ref()
        .map(|c| c.instance_name.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "fortal-whatsapp".to_string());
    let token = cfg
        .as_ref()
        .map(|c| c.api_token.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "fortal-evo-2026".to_string());

    // Garante que a config padrão está salva para esta loja
    let _ = sqlx::query(
        r#"
        INSERT INTO deliv_chatbot_config
            (cliente_id, enabled, provider, api_url, instance_name, api_token, public_base_url)
        VALUES (?, 1, 'evolution', ?, ?, ?, 'http://localhost:5173')
        ON DUPLICATE KEY UPDATE
            enabled = 1,
            provider = 'evolution',
            api_url = IF(api_url LIKE 'http%', api_url, VALUES(api_url)),
            instance_name = IF(instance_name <> '', instance_name, VALUES(instance_name)),
            api_token = IF(api_token <> '', api_token, VALUES(api_token))
        "#,
    )
    .bind(claims.cliente_id)
    .bind(&api_url)
    .bind(&instance)
    .bind(&token)
    .execute(&state.db)
    .await;

    let http = build_http();

    // 1. Checa se já está conectado
    let state_url = format!("{api_url}/instance/connectionState/{instance}");
    if let Ok(r) = http.get(&state_url).header("apikey", &token).send().await {
        if let Ok(v) = r.json::<Value>().await {
            let st = v
                .pointer("/instance/state")
                .or_else(|| v.get("state"))
                .and_then(|x| x.as_str())
                .unwrap_or("");
            if st == "open" {
                return Ok(Json(json!({
                    "ok": true,
                    "connected": true,
                    "qrcode_base64": null,
                })));
            }
        }
    }

    // 2. Pede QR Code da instância existente
    let connect_url = format!("{api_url}/instance/connect/{instance}");
    let resp = http
        .get(&connect_url)
        .header("apikey", &token)
        .send()
        .await
        .map_err(|e| AppError::BadRequest(format!("Não consegui conectar na Evolution API ({api_url}): {e}")))?;

    if resp.status().is_success() {
        let v: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        let b64 = v
            .get("base64")
            .or_else(|| v.pointer("/qrcode/base64"))
            .and_then(|x| x.as_str())
            .map(|s| s.to_string());
        if b64.is_some() {
            return Ok(Json(json!({
                "ok": true,
                "connected": false,
                "qrcode_base64": b64,
            })));
        }
    }

    // 3. Se a instância ainda não existir, cria automaticamente já com webhook
    let create_url = format!("{api_url}/instance/create");
    let create_resp = http
        .post(&create_url)
        .header("apikey", &token)
        .json(&json!({
            "instanceName": instance,
            "integration": "WHATSAPP-BAILEYS",
            "qrcode": true,
            "webhook": {
                "url": format!("http://host.docker.internal:3001/api/public/chatbot/webhook/{}", claims.cliente_id),
                "byEvents": false,
                "base64": false,
                "events": ["MESSAGES_UPSERT"]
            }
        }))
        .send()
        .await
        .map_err(|e| AppError::BadRequest(format!("Erro ao criar instância WhatsApp: {e}")))?;

    let v: Value = create_resp.json().await.unwrap_or_else(|_| json!({}));
    let b64 = v
        .pointer("/qrcode/base64")
        .or_else(|| v.get("base64"))
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());

    Ok(Json(json!({
        "ok": true,
        "connected": false,
        "qrcode_base64": b64,
    })))
}

async fn test_send(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<TestSendPayload>,
) -> ApiResult<Json<Value>> {
    let cfg = load_chatbot_row(&state.db, claims.cliente_id)
        .await?
        .ok_or_else(|| AppError::BadRequest("Salve a configuração do Chatbot primeiro.".into()))?;

    let msg = p
        .message
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("🤖 Teste do Chatbot FortalDelivery! Sua integração WhatsApp está funcionando.");

    match send_whatsapp_message(&cfg, &p.phone, msg).await {
        Ok(()) => {
            log_message(&state.db, claims.cliente_id, "out", &p.phone, msg, "sent").await;
            Ok(Json(json!({ "ok": true, "message": "Mensagem de teste enviada no WhatsApp!" })))
        }
        Err(e) => {
            log_message(&state.db, claims.cliente_id, "out", &p.phone, msg, "failed").await;
            Err(AppError::BadRequest(e))
        }
    }
}

async fn build_bot_reply(
    db: &MySqlPool,
    cliente_id: i32,
    cfg: &ChatbotConfigRow,
    phone_raw: &str,
    incoming_text: &str,
) -> String {
    let store_row: Option<(String, String, Option<String>, Option<String>, Option<String>)> =
        sqlx::query_as(
            r#"
            SELECT c.nome, c.sigla, c.endereco, c.numero, c.bairro
            FROM deliv_cliente c
            WHERE c.id = ?
            LIMIT 1
            "#,
        )
        .bind(cliente_id)
        .fetch_optional(db)
        .await
        .ok()
        .flatten();

    let (store_name, sigla, endereco, numero, bairro) = store_row.unwrap_or_else(|| {
        (
            "Nosso Restaurante".to_string(),
            "loja".to_string(),
            None,
            None,
            None,
        )
    });

    let func_row: Option<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT func_dias, func_hora FROM deliv_funcionamento WHERE func_cliente_id = ? LIMIT 1",
    )
    .bind(cliente_id)
    .fetch_optional(db)
    .await
    .ok()
    .flatten();

    let (func_dias, func_hora) = func_row.unwrap_or((None, None));
    let is_open =
        crate::routes::public::check_is_open(func_dias.as_deref(), func_hora.as_deref());
    let (_, _, today_hours_label) =
        crate::routes::public::build_business_hours_summary(func_dias.as_deref(), func_hora.as_deref());
    let horario_txt = if !today_hours_label.is_empty() {
        today_hours_label
    } else {
        "Consulte nosso cardápio".to_string()
    };

    let base_url = if cfg.public_base_url.trim().is_empty() {
        "http://localhost:5173"
    } else {
        cfg.public_base_url.trim_end_matches('/')
    };
    let cardapio_link = format!("{base_url}/pedir/{sigla}");

    let addr_parts: Vec<String> = [endereco, numero, bairro]
        .into_iter()
        .flatten()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let addr_txt = if addr_parts.is_empty() {
        "Consulte no cardápio".to_string()
    } else {
        addr_parts.join(", ")
    };

    // Se o modo Inteligência Artificial estiver ativo e com API Key configurada,
    // responde como um atendente humano real usando os dados vivos do restaurante!
    if cfg.ai_enabled == 1 && !cfg.ai_api_key.trim().is_empty() {
        match generate_ai_reply(
            db,
            cliente_id,
            cfg,
            phone_raw,
            incoming_text,
            &store_name,
            &cardapio_link,
            &horario_txt,
            is_open,
            &addr_txt,
        )
        .await
        {
            Ok(ai_reply) if !ai_reply.trim().is_empty() => return ai_reply,
            Ok(_) => {}
            Err(e) => {
                tracing::warn!("Chatbot IA falhou cliente_id={cliente_id}, usando fallback: {e}");
            }
        }
    }

    let lower = incoming_text.trim().to_lowercase();

    // Opção 4: Falar com um atendente humano (pausa o robô para este contato)
    if lower == "4"
        || lower.contains("atendente")
        || lower.contains("humano")
        || lower.contains("falar com alguem")
        || lower.contains("falar com alguém")
        || lower.contains("reclamacao")
        || lower.contains("reclamação")
        || lower.contains("problema")
        || lower.contains("faltou")
        || lower.contains("veio errado")
        || lower.contains("cancelar")
        || lower.contains("ajuda")
        || lower.contains("suporte")
    {
        log_message(db, cliente_id, "human", phone_raw, "[Cliente solicitou atendente]", "sent").await;
        return format!(
            "👩‍💻 Certo! Já chamei um atendente da *{store_name}* para falar com você por aqui.\n\nAguarde um pouquinho que já vamos te responder! _(Pausei o robô para não atrapalhar sua conversa.)_"
        );
    }

    // Opção 1: Cardápio / Fazer pedido (obs: "menu" mostra o menu completo de opções)
    if lower == "1"
        || lower.contains("cardapio")
        || lower.contains("cardápio")
        || lower.contains("pedir")
        || lower.contains("manda o link")
        || lower.contains("mande o link")
        || lower.contains("preco")
        || lower.contains("preço")
        || lower.contains("valor")
        || lower.contains("sabores")
    {
        return format!(
            "🍔 *Cardápio Online — {store_name}*\n\nVeja todos os itens, preços e faça seu pedido rapidinho pelo link abaixo:\n👉 {cardapio_link}\n\nSe precisar de outra opção, digite *menu* ou *4* para falar com um atendente."
        );
    }

    // Opção 2: Como está meu pedido / Se tá longe ou perto / Demora
    if lower == "2"
        || lower.contains("pedido")
        || lower.contains("status")
        || lower.contains("rastrear")
        || lower.contains("acompanhar")
        || lower.contains("demora")
        || lower.contains("longe")
        || lower.contains("perto")
        || lower.contains("saiu")
        || lower.contains("chegando")
        || lower.contains("entregador")
        || lower.contains("motoboy")
        || lower.contains("cade")
        || lower.contains("cadê")
        || lower.contains("onde ta")
        || lower.contains("onde tá")
        || lower.contains("onde esta")
        || lower.contains("onde está")
    {
        let digits: String = phone_raw.chars().filter(|c| c.is_ascii_digit()).collect();
        let last10 = if digits.len() > 11 {
            &digits[digits.len() - 11..]
        } else {
            digits.as_str()
        };

        let last_order: Option<(i32, i32, String, String, i32, String)> = if last10.len() >= 8 {
            sqlx::query_as(
                r#"
                SELECT dp.pedido_sequencial, CAST(dp.status AS SIGNED), COALESCE(dp.rastreio, ''),
                       COALESCE(ds.status_descr, 'Em andamento'),
                       CAST(dp.total AS SIGNED),
                       COALESCE(de.nome, 'nosso entregador')
                FROM deliv_pedidos dp
                JOIN deliv_user du ON du.id = dp.user_id
                LEFT JOIN deliv_status ds ON ds.id = dp.status
                LEFT JOIN deliv_entregadores de ON de.id = dp.entregador_id
                WHERE dp.cliente_id = ?
                  AND REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(du.celular, '(', ''), ')', ''), '-', ''), ' ', ''), '+', '') LIKE ?
                ORDER BY dp.pedido_num DESC
                LIMIT 1
                "#,
            )
            .bind(cliente_id)
            .bind(format!("%{}", &last10[last10.len().saturating_sub(8)..]))
            .fetch_optional(db)
            .await
            .ok()
            .flatten()
        } else {
            None
        };

        if let Some((seq, status_id, rastreio, status_descr, total_cents, driver_name)) = last_order {
            let total_fmt = format!("R$ {:.2}", (total_cents as f64) / 100.0).replace('.', ",");
            let track_link = format!("{base_url}/pedido/{rastreio}");
            let detalhe = match status_id {
                1 => "Recebemos seu pedido e ele já está na fila para entrar na cozinha! 🕒".to_string(),
                2 => "Seu pedido já está sendo preparado na cozinha neste momento! 👨‍🍳🔥".to_string(),
                3 => format!("Seu pedido já *saiu para entrega* com *{driver_name}* e está a caminho! Fique atento ao portão. 🛵💨"),
                12 => "Seu pedido já está *prontinho esperando você no balcão* para retirada! 🏪".to_string(),
                4 | 6 => "Seu pedido já consta como *entregue / finalizado*! ✅".to_string(),
                5 => "Este pedido consta como *cancelado*. Digite *4* se quiser falar com um atendente.".to_string(),
                _ => format!("Status atual: *{status_descr}*."),
            };
            return format!(
                "📦 *Seu último pedido (#{seq})*\n• Situação: {detalhe}\n• Total: *{total_fmt}*\n\nAcompanhe em tempo real:\n👉 {track_link}\n\nSe precisar falar com a gente, digite *4*."
            );
        }

        return format!(
            "📦 Não encontrei nenhum pedido recente para este número na *{store_name}*.\n\nPara fazer um novo pedido, acesse nosso cardápio:\n👉 {cardapio_link}\n\nOu digite *4* para falar com um atendente."
        );
    }

    // Opção 3: Horário, Endereço e Pagamento
    if lower == "3"
        || lower.contains("horario")
        || lower.contains("horário")
        || lower.contains("aberto")
        || lower.contains("fechado")
        || lower.contains("abre")
        || lower.contains("fecha")
        || lower.contains("endereco")
        || lower.contains("endereço")
        || lower.contains("onde fica")
        || lower.contains("localizacao")
        || lower.contains("localização")
        || lower.contains("pix")
        || lower.contains("cartao")
        || lower.contains("cartão")
        || lower.contains("pagamento")
        || lower.contains("taxa")
        || lower.contains("frete")
    {
        let now_str = Local::now().format("%H:%M").to_string();
        return format!(
            "🕒 *Informações — {store_name}*\n• Status agora ({now_str}): *{}*\n• Horário: *{horario_txt}*\n• Endereço: {addr_txt}\n• Pagamento: PIX, Cartão e Dinheiro (consulte no cardápio)\n\nCardápio online:\n👉 {cardapio_link}\n\nDigite *4* se precisar falar com um atendente.",
            if is_open { "Aberto" } else { "Fechado" }
        );
    }

    // Saudação / padrão
    let template = if is_open {
        cfg.welcome_message
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(default_welcome)
    } else {
        cfg.closed_message
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(default_closed)
    };

    template
        .replace("{loja}", &store_name)
        .replace("{cardapio}", &cardapio_link)
        .replace("{horario}", &horario_txt)
        .replace("{status_loja}", if is_open { "Aberto" } else { "Fechado" })
}

async fn simulate_chat(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<SimulateChatPayload>,
) -> ApiResult<Json<Value>> {
    let cfg = load_chatbot_row(&state.db, claims.cliente_id)
        .await?
        .unwrap_or(ChatbotConfigRow {
            enabled: 1,
            provider: "evolution".to_string(),
            api_url: String::new(),
            instance_name: String::new(),
            api_token: String::new(),
            client_token: String::new(),
            public_base_url: "http://localhost:5173".to_string(),
            auto_reply_enabled: 1,
            notify_on_placed: 1,
            notify_on_prep: 1,
            notify_on_delivery: 1,
            notify_on_finished: 0,
            notify_on_canceled: 1,
            welcome_cooldown_minutes: 240,
            ai_enabled: 0,
            ai_provider: "gemini".to_string(),
            ai_model: "gemini-2.5-flash".to_string(),
            ai_api_key: String::new(),
            ai_instructions: Some(default_ai_instructions()),
            welcome_message: Some(default_welcome()),
            closed_message: Some(default_closed()),
            msg_placed: Some(default_msg_placed()),
            msg_prep: Some(default_msg_prep()),
            msg_delivery: Some(default_msg_delivery()),
            msg_ready_pickup: Some(default_msg_ready_pickup()),
            msg_finished: Some(default_msg_finished()),
            msg_canceled: Some(default_msg_canceled()),
        });

    let phone = p.phone.as_deref().unwrap_or("85999999999");
    let reply = build_bot_reply(&state.db, claims.cliente_id, &cfg, phone, &p.message).await;
    Ok(Json(json!({ "ok": true, "reply": reply })))
}

async fn handle_webhook(
    State(state): State<AppState>,
    Path(cliente_id): Path<i32>,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    let Some(cfg) = load_chatbot_row(&state.db, cliente_id).await? else {
        return Ok(Json(json!({ "ok": true, "ignored": "not_configured" })));
    };
    if cfg.enabled != 1 || cfg.auto_reply_enabled != 1 {
        return Ok(Json(json!({ "ok": true, "ignored": "disabled" })));
    }

    // Extrai telefone e texto suportando Evolution API, Z-API e Meta WhatsApp Cloud API
    let mut from_phone = String::new();
    let mut text = String::new();
    let mut from_me = false;
    let mut is_self_chat = false;

    // 1. Evolution API
    if let Some(data) = body.get("data") {
        let remote_jid = data
            .pointer("/key/remoteJid")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        // Ignora grupos e status do WhatsApp
        if remote_jid.ends_with("@g.us") || remote_jid == "status@broadcast" {
            return Ok(Json(json!({ "ok": true, "ignored": "group_or_status" })));
        }

        from_me = data
            .pointer("/key/fromMe")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let sender_jid = body.get("sender").and_then(|v| v.as_str()).unwrap_or("");
        let effective_jid = if remote_jid.ends_with("@lid") {
            data.pointer("/key/remoteJidAlt")
                .and_then(|v| v.as_str())
                .unwrap_or(remote_jid)
        } else {
            remote_jid
        };
        let remote_digits = effective_jid.split('@').next().unwrap_or("");
        let sender_digits = sender_jid.split('@').next().unwrap_or("");
        if from_me && !remote_digits.is_empty() && remote_digits == sender_digits {
            is_self_chat = true;
        }

        from_phone = remote_digits.to_string();
        if let Some(t) = data
            .pointer("/message/conversation")
            .or_else(|| data.pointer("/message/extendedTextMessage/text"))
            .or_else(|| data.pointer("/message/buttonsResponseMessage/selectedDisplayText"))
            .and_then(|v| v.as_str())
        {
            text = t.to_string();
        }
    }

    // 2. Z-API
    if from_phone.is_empty() {
        from_me = body.get("fromMe").and_then(|v| v.as_bool()).unwrap_or(false);
        if let Some(p) = body.get("phone").and_then(|v| v.as_str()) {
            from_phone = p.to_string();
        }
        if let Some(t) = body
            .pointer("/text/message")
            .or_else(|| body.get("message"))
            .and_then(|v| v.as_str())
        {
            text = t.to_string();
        }
    }

    // 3. Meta WhatsApp Cloud API
    if from_phone.is_empty() {
        if let Some(msg0) = body.pointer("/entry/0/changes/0/value/messages/0") {
            if let Some(p) = msg0.get("from").and_then(|v| v.as_str()) {
                from_phone = p.to_string();
            }
            if let Some(t) = msg0.pointer("/text/body").and_then(|v| v.as_str()) {
                text = t.to_string();
            }
        }
    }

    // Se for mensagem enviada pelo próprio número, só responde se for no chat "Você" (auto-teste)
    // e não for uma resposta que o próprio robô acabou de mandar (evita loop infinito).
    let looks_like_bot_reply = text.contains("🤖")
        || text.contains("🍔")
        || text.contains("🍽️")
        || text.contains("📦")
        || text.contains("🕒")
        || text.contains("👋")
        || text.contains("👩‍💻")
        || text.contains("Cardápio Online")
        || text.contains("Cardápio online:")
        || text.contains("Menu Rápido")
        || text.contains("Último pedido")
        || text.contains("Seu último pedido");

    // Verifica se essa exata mensagem foi enviada pelo próprio robô nos últimos 20s (evita loop infinito no modo IA)
    let was_just_sent_by_bot: i64 = if from_me && !text.trim().is_empty() {
        sqlx::query_scalar(
            r#"
            SELECT COUNT(*)
            FROM deliv_chatbot_logs
            WHERE cliente_id = ?
              AND direction = 'out'
              AND message = ?
              AND created_at >= DATE_SUB(NOW(), INTERVAL 20 SECOND)
            "#,
        )
        .bind(cliente_id)
        .bind(text.trim())
        .fetch_one(&state.db)
        .await
        .unwrap_or(0)
    } else {
        0
    };

    let is_bot_echo = looks_like_bot_reply || was_just_sent_by_bot > 0;

    tracing::info!(
        "Chatbot webhook cliente_id={cliente_id} from={from_phone} from_me={from_me} self_chat={is_self_chat} ai={} text={text:?}",
        cfg.ai_enabled == 1 && !cfg.ai_api_key.trim().is_empty()
    );

    // Se o próprio atendente respondeu a um cliente (não auto-teste e não resposta do robô),
    // registra pausa humana para o robô não atrapalhar a conversa!
    if from_me && !is_self_chat && !is_bot_echo && !from_phone.trim().is_empty() {
        log_message(&state.db, cliente_id, "human", &from_phone, "[Atendimento humano]", "sent").await;
        return Ok(Json(json!({ "ok": true, "ignored": "human_handoff" })));
    }

    if (from_me && (!is_self_chat || is_bot_echo))
        || from_phone.trim().is_empty()
        || text.trim().is_empty()
    {
        return Ok(Json(json!({ "ok": true, "ignored": "empty_or_self" })));
    }

    let ai_mode = cfg.ai_enabled == 1 && !cfg.ai_api_key.trim().is_empty();

    if ai_mode {
        // No modo IA real, conversa livremente sem exigir palavras-chave!
        // Só pausa se um atendente humano falou com este cliente nos últimos 30 minutos.
        if !is_self_chat {
            let human_recent: i64 = sqlx::query_scalar(
                r#"
                SELECT COUNT(*)
                FROM deliv_chatbot_logs
                WHERE cliente_id = ?
                  AND phone = ?
                  AND direction = 'human'
                  AND created_at >= DATE_SUB(NOW(), INTERVAL 30 MINUTE)
                "#,
            )
            .bind(cliente_id)
            .bind(&from_phone)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);
            if human_recent > 0 {
                tracing::info!("Chatbot IA pausado (atendimento humano ativo) para {from_phone}");
                return Ok(Json(json!({ "ok": true, "ignored": "human_active" })));
            }
        }
    } else {
        // Modo bot pronto de atendimento: entende naturalmente pedidos, cardápio, entrega, horário e atendente
        let lower = text.trim().to_lowercase();
        let is_explicit_command = matches!(
            lower.as_str(),
            "1" | "2" | "3" | "4" | "menu" | "opcoes" | "opções" | "cardapio" | "cardápio" | "pedir"
        ) || lower.contains("cardapio")
            || lower.contains("cardápio")
            || lower.contains("pedir")
            || lower.contains("manda o link")
            || lower.contains("mande o link")
            || lower.contains("preco")
            || lower.contains("preço")
            || lower.contains("valor")
            || lower.contains("sabores")
            || lower.contains("pedido")
            || lower.contains("acompanhar")
            || lower.contains("rastrear")
            || lower.contains("status")
            || lower.contains("demora")
            || lower.contains("longe")
            || lower.contains("perto")
            || lower.contains("saiu")
            || lower.contains("chegando")
            || lower.contains("entregador")
            || lower.contains("motoboy")
            || lower.contains("cade")
            || lower.contains("cadê")
            || lower.contains("onde ta")
            || lower.contains("onde tá")
            || lower.contains("onde esta")
            || lower.contains("onde está")
            || lower.contains("horario")
            || lower.contains("horário")
            || lower.contains("aberto")
            || lower.contains("fechado")
            || lower.contains("abre")
            || lower.contains("fecha")
            || lower.contains("endereco")
            || lower.contains("endereço")
            || lower.contains("onde fica")
            || lower.contains("localizacao")
            || lower.contains("localização")
            || lower.contains("pix")
            || lower.contains("cartao")
            || lower.contains("cartão")
            || lower.contains("pagamento")
            || lower.contains("taxa")
            || lower.contains("frete")
            || lower.contains("atendente")
            || lower.contains("humano")
            || lower.contains("falar com alguem")
            || lower.contains("falar com alguém")
            || lower.contains("reclamacao")
            || lower.contains("reclamação")
            || lower.contains("problema")
            || lower.contains("faltou")
            || lower.contains("veio errado")
            || lower.contains("cancelar")
            || lower.contains("ajuda")
            || lower.contains("suporte");

        if !is_explicit_command {
            if cfg.welcome_cooldown_minutes < 0 {
                return Ok(Json(json!({ "ok": true, "ignored": "keyword_only_mode" })));
            }
            let cooldown = cfg.welcome_cooldown_minutes.max(1);
            let recent_count: i64 = sqlx::query_scalar(
                r#"
                SELECT COUNT(*)
                FROM deliv_chatbot_logs
                WHERE cliente_id = ?
                  AND phone = ?
                  AND direction IN ('out', 'human')
                  AND status = 'sent'
                  AND created_at >= DATE_SUB(NOW(), INTERVAL ? MINUTE)
                "#,
            )
            .bind(cliente_id)
            .bind(&from_phone)
            .bind(cooldown)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);

            if recent_count > 0 {
                tracing::info!(
                    "Chatbot anti-spam: ignorando boas-vindas repetida para {from_phone} (cooldown={cooldown}min)"
                );
                return Ok(Json(json!({ "ok": true, "ignored": "cooldown" })));
            }
        }
    }

    log_message(&state.db, cliente_id, "in", &from_phone, &text, "received").await;

    let reply = build_bot_reply(&state.db, cliente_id, &cfg, &from_phone, &text).await;
    match send_whatsapp_message(&cfg, &from_phone, &reply).await {
        Ok(()) => {
            log_message(&state.db, cliente_id, "out", &from_phone, &reply, "sent").await;
        }
        Err(e) => {
            tracing::warn!("Chatbot resposta falhou cliente_id={cliente_id}: {e}");
            log_message(&state.db, cliente_id, "out", &from_phone, &reply, "failed").await;
        }
    }

    Ok(Json(json!({ "ok": true })))
}

/// Dispara notificação automática no WhatsApp do cliente quando o status de um pedido muda no painel.
pub async fn notify_order_status_whatsapp(
    db: MySqlPool,
    cliente_id: i32,
    pedido_num: i32,
    new_status: i32,
) {
    let Ok(Some(cfg)) = load_chatbot_row(&db, cliente_id).await else {
        return;
    };
    if cfg.enabled != 1 || cfg.api_token.trim().is_empty() {
        return;
    }

    let template = match new_status {
        1 if cfg.notify_on_placed == 1 => cfg
            .msg_placed
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(default_msg_placed),
        2 if cfg.notify_on_prep == 1 => cfg
            .msg_prep
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(default_msg_prep),
        3 if cfg.notify_on_delivery == 1 => cfg
            .msg_delivery
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(default_msg_delivery),
        12 if cfg.notify_on_delivery == 1 => cfg
            .msg_ready_pickup
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(default_msg_ready_pickup),
        4 | 6 if cfg.notify_on_finished == 1 => cfg
            .msg_finished
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(default_msg_finished),
        5 if cfg.notify_on_canceled == 1 => cfg
            .msg_canceled
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(default_msg_canceled),
        _ => return,
    };

    let row: Option<(i32, i32, String, String, String, String, String, String)> = sqlx::query_as(
        r#"
        SELECT dp.pedido_sequencial, CAST(dp.total AS SIGNED), COALESCE(dp.rastreio, ''),
               COALESCE(du.nome, 'Cliente'), COALESCE(du.celular, ''),
               COALESCE(dp.dados_entrega, ''),
               COALESCE(dc.nome, 'Nossa Loja'),
               COALESCE(de.nome, 'nosso entregador')
        FROM deliv_pedidos dp
        LEFT JOIN deliv_user du ON du.id = dp.user_id
        LEFT JOIN deliv_cliente dc ON dc.id = dp.cliente_id
        LEFT JOIN deliv_entregadores de ON de.id = dp.entregador_id
        WHERE dp.pedido_num = ? AND dp.cliente_id = ?
        LIMIT 1
        "#,
    )
    .bind(pedido_num)
    .bind(cliente_id)
    .fetch_optional(&db)
    .await
    .ok()
    .flatten();

    let Some((seq, total_cents, rastreio, customer_name, raw_phone, dados_entrega, store_name, driver_name)) = row else {
        return;
    };

    // Se o celular do usuário estiver vazio (ex: pedido de retirada ou convidado), busca no JSON dados_entrega
    let mut phone = raw_phone.trim().to_string();
    if phone.is_empty() || phone == "00000000000" {
        if let Ok(de_json) = serde_json::from_str::<Value>(&dados_entrega) {
            if let Some(p) = de_json
                .get("retirada_telefone")
                .or_else(|| de_json.get("telefone"))
                .or_else(|| de_json.get("celular"))
                .and_then(|v| v.as_str())
            {
                phone = p.trim().to_string();
            }
        }
    }
    if phone.is_empty() || phone == "00000000000" {
        return;
    }

    let base_url = if cfg.public_base_url.trim().is_empty() {
        "http://localhost:5173"
    } else {
        cfg.public_base_url.trim_end_matches('/')
    };
    let track_link = format!("{base_url}/pedido/{rastreio}");
    let total_fmt = format!("R$ {:.2}", (total_cents as f64) / 100.0).replace('.', ",");
    let first_name = customer_name.split_whitespace().next().unwrap_or("Cliente");

    let msg = template
        .replace("{cliente}", first_name)
        .replace("{pedido}", &seq.to_string())
        .replace("{total}", &total_fmt)
        .replace("{link}", &track_link)
        .replace("{loja}", &store_name)
        .replace("{entregador}", &driver_name);

    match send_whatsapp_message(&cfg, &phone, &msg).await {
        Ok(()) => log_message(&db, cliente_id, "out", &phone, &msg, "sent").await,
        Err(e) => {
            tracing::warn!("Chatbot status notify falhou pedido={pedido_num}: {e}");
            log_message(&db, cliente_id, "out", &phone, &msg, "failed").await;
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn generate_ai_reply(
    db: &MySqlPool,
    cliente_id: i32,
    cfg: &ChatbotConfigRow,
    phone_raw: &str,
    incoming_text: &str,
    store_name: &str,
    cardapio_link: &str,
    horario_txt: &str,
    is_open: bool,
    addr_txt: &str,
) -> Result<String, String> {
    // 1. Carrega o cardápio real ativo da loja (até 80 itens)
    let menu_rows: Vec<(String, String, i32, Option<String>)> = sqlx::query_as(
        r#"
        SELECT COALESCE(c.cat_descr, 'Cardápio'), p.prd_descr,
               CAST(p.prd_preco AS SIGNED), p.prd_obs
        FROM deliv_produtos p
        LEFT JOIN deliv_categorias c ON c.cat_id = p.prd_categoria AND c.cliente_id = p.cliente_id
        WHERE p.cliente_id = ?
          AND p.prd_disponivel = 1
          AND p.visible = 1
          AND p.prd_categoria > 0
        ORDER BY COALESCE(c.cat_prioridade, 999) ASC, p.prd_id ASC
        LIMIT 80
        "#,
    )
    .bind(cliente_id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    let mut menu_ctx = String::new();
    let mut last_cat = String::new();
    for (cat, name, price_cents, obs) in menu_rows {
        if cat != last_cat {
            menu_ctx.push_str(&format!("\n[{cat}]\n"));
            last_cat = cat;
        }
        let price_str = if price_cents > 0 {
            format!("R$ {:.2}", (price_cents as f64) / 100.0).replace('.', ",")
        } else {
            "A partir / ver opções no cardápio".to_string()
        };
        let obs_short = obs
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                let t: String = s.chars().take(70).collect();
                format!(" ({t})")
            })
            .unwrap_or_default();
        menu_ctx.push_str(&format!("- {name}: {price_str}{obs_short}\n"));
    }
    if menu_ctx.is_empty() {
        menu_ctx.push_str("(Consulte o cardápio online no link)\n");
    }

    // 2. Carrega os últimos 3 pedidos reais deste cliente pelo telefone
    let digits: String = phone_raw.chars().filter(|c| c.is_ascii_digit()).collect();
    let last8 = if digits.len() >= 8 {
        &digits[digits.len() - 8..]
    } else {
        ""
    };
    let orders_rows: Vec<(i32, String, String, i32, String)> = if !last8.is_empty() {
        sqlx::query_as(
            r#"
            SELECT dp.pedido_sequencial, COALESCE(dp.rastreio, ''),
                   COALESCE(ds.status_descr, 'Em andamento'),
                   CAST(dp.total AS SIGNED),
                   DATE_FORMAT(dp.data_pedido, '%d/%m %H:%i')
            FROM deliv_pedidos dp
            JOIN deliv_user du ON du.id = dp.user_id
            LEFT JOIN deliv_status ds ON ds.id = dp.status
            WHERE dp.cliente_id = ?
              AND REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(du.celular, '(', ''), ')', ''), '-', ''), ' ', ''), '+', '') LIKE ?
            ORDER BY dp.pedido_num DESC
            LIMIT 3
            "#,
        )
        .bind(cliente_id)
        .bind(format!("%{last8}"))
        .fetch_all(db)
        .await
        .unwrap_or_default()
    } else {
        Vec::new()
    };

    let base_url = if cfg.public_base_url.trim().is_empty() {
        "http://localhost:5173"
    } else {
        cfg.public_base_url.trim_end_matches('/')
    };
    let mut orders_ctx = String::new();
    for (seq, rastreio, st, total_cents, dt) in orders_rows {
        let total_fmt = format!("R$ {:.2}", (total_cents as f64) / 100.0).replace('.', ",");
        orders_ctx.push_str(&format!(
            "- Pedido #{seq} ({dt}): Status = {st}, Total = {total_fmt}, Link rastreio = {base_url}/pedido/{rastreio}\n"
        ));
    }
    if orders_ctx.is_empty() {
        orders_ctx.push_str("Nenhum pedido recente encontrado para este número.\n");
    }

    // 3. Carrega histórico recente da conversa (últimas 10 mensagens das últimas 2 horas)
    let hist_rows: Vec<(String, String)> = sqlx::query_as(
        r#"
        SELECT direction, message
        FROM deliv_chatbot_logs
        WHERE cliente_id = ?
          AND phone = ?
          AND direction IN ('in', 'out')
          AND status IN ('received', 'sent')
          AND created_at >= DATE_SUB(NOW(), INTERVAL 2 HOUR)
        ORDER BY id DESC
        LIMIT 10
        "#,
    )
    .bind(cliente_id)
    .bind(phone_raw)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    let instructions = cfg
        .ai_instructions
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(default_ai_instructions);

    let now_str = Local::now().format("%d/%m/%Y %H:%M").to_string();
    let system_prompt = format!(
        "{instructions}\n\n\
         === DADOS REAIS DO RESTAURANTE (AGORA: {now_str}) ===\n\
         - Nome: {store_name}\n\
         - Status agora: {}\n\
         - Horário de funcionamento: {horario_txt}\n\
         - Endereço: {addr_txt}\n\
         - Link oficial do cardápio online: {cardapio_link}\n\n\
         === CARDÁPIO REAL ATUAL ===\n\
         {menu_ctx}\n\
         === ÚLTIMOS PEDIDOS DESTE CLIENTE ===\n\
         {orders_ctx}\n\
         Regras importantes:\n\
         - Responda em Português do Brasil, de forma natural, calorosa e objetiva (máximo 4-5 linhas por resposta).\n\
         - Nunca invente itens, promoções ou preços fora do cardápio acima.\n\
         - Se o cliente quiser pedir ou ver o cardápio completo, envie sempre o link: {cardapio_link}\n\
         - Se o cliente perguntar sobre o pedido dele, use os dados reais acima com o link de rastreio.",
        if is_open { "ABERTO" } else { "FECHADO" }
    );

    let http = build_http();
    let api_key = cfg.ai_api_key.trim();
    let provider = cfg.ai_provider.trim().to_lowercase();
    let model = cfg.ai_model.trim();

    if provider == "gemini" {
        let model_name = if model.is_empty() {
            "gemini-2.5-flash"
        } else {
            model
        };
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{model_name}:generateContent?key={api_key}"
        );
        let mut contents: Vec<Value> = Vec::new();
        for (dir, msg) in hist_rows.into_iter().rev() {
            // Evita duplicar a última mensagem do usuário que já acabou de ser logada
            if dir == "in" && msg.trim() == incoming_text.trim() {
                continue;
            }
            let role = if dir == "in" { "user" } else { "model" };
            contents.push(json!({
                "role": role,
                "parts": [{ "text": msg }]
            }));
        }
        contents.push(json!({
            "role": "user",
            "parts": [{ "text": incoming_text }]
        }));

        let resp = http
            .post(&url)
            .json(&json!({
                "systemInstruction": {
                    "parts": [{ "text": system_prompt }]
                },
                "contents": contents,
                "generationConfig": {
                    "temperature": 0.4,
                    "maxOutputTokens": 450
                }
            }))
            .send()
            .await
            .map_err(|e| format!("Erro de rede Gemini: {e}"))?;

        if !resp.status().is_success() {
            let st = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            return Err(format!("Gemini HTTP {st}: {body}"));
        }
        let v: Value = resp.json().await.map_err(|e| format!("Gemini JSON: {e}"))?;
        let reply = v
            .pointer("/candidates/0/content/parts/0/text")
            .and_then(|x| x.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Gemini retornou resposta vazia".to_string())?;
        return Ok(reply);
    }

    // OpenAI ou Groq (formato compatível OpenAI Chat Completions)
    let (endpoint, default_model) = if provider == "groq" {
        (
            "https://api.groq.com/openai/v1/chat/completions",
            "llama-3.3-70b-versatile",
        )
    } else {
        ("https://api.openai.com/v1/chat/completions", "gpt-4o-mini")
    };
    let model_name = if model.is_empty() { default_model } else { model };

    let mut messages: Vec<Value> = vec![json!({
        "role": "system",
        "content": system_prompt
    })];
    for (dir, msg) in hist_rows.into_iter().rev() {
        if dir == "in" && msg.trim() == incoming_text.trim() {
            continue;
        }
        let role = if dir == "in" { "user" } else { "assistant" };
        messages.push(json!({ "role": role, "content": msg }));
    }
    messages.push(json!({ "role": "user", "content": incoming_text }));

    let resp = http
        .post(endpoint)
        .bearer_auth(api_key)
        .json(&json!({
            "model": model_name,
            "messages": messages,
            "temperature": 0.4,
            "max_tokens": 450
        }))
        .send()
        .await
        .map_err(|e| format!("Erro de rede IA ({provider}): {e}"))?;

    if !resp.status().is_success() {
        let st = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("IA {provider} HTTP {st}: {body}"));
    }
    let v: Value = resp.json().await.map_err(|e| format!("IA JSON: {e}"))?;
    let reply = v
        .pointer("/choices/0/message/content")
        .and_then(|x| x.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "IA retornou resposta vazia".to_string())?;
    Ok(reply)
}

/// Envia uma mensagem de texto direta pelo WhatsApp configurado na loja (ex: código de recuperação de senha).
pub async fn send_store_whatsapp_text(
    db: &MySqlPool,
    cliente_id: i32,
    phone_raw: &str,
    text: &str,
) -> Result<(), String> {
    let cfg = load_chatbot_row(db, cliente_id)
        .await
        .map_err(|e| format!("Erro ao carregar config WhatsApp: {e}"))?
        .ok_or_else(|| "WhatsApp da loja não está configurado.".to_string())?;
    if cfg.api_token.trim().is_empty() {
        return Err("WhatsApp da loja não está conectado para envio automático.".to_string());
    }
    send_whatsapp_message(&cfg, phone_raw, text).await
}
