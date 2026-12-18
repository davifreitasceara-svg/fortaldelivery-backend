use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, MySqlPool};

use crate::{
    auth::Claims,
    error::{ApiResult, AppError},
    routes::access::get_user_access_context,
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/cash-register/current", get(get_current_cash_register))
        .route("/cash-register/open", post(open_cash_register))
        .route("/cash-register/movement", post(add_cash_movement))
        .route("/cash-register/close", post(close_cash_register))
}

async fn ensure_cash_register_tables(db: &MySqlPool) {
    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_caixa_sessoes (
            id INT AUTO_INCREMENT PRIMARY KEY,
            cliente_id INT NOT NULL,
            opened_by VARCHAR(120) NOT NULL DEFAULT '',
            closed_by VARCHAR(120) NULL,
            status VARCHAR(20) NOT NULL DEFAULT 'open',
            opening_balance_cents INT NOT NULL DEFAULT 0,
            expected_cash_cents INT NOT NULL DEFAULT 0,
            counted_cash_cents INT NOT NULL DEFAULT 0,
            difference_cents INT NOT NULL DEFAULT 0,
            sales_total_cents INT NOT NULL DEFAULT 0,
            sales_count INT NOT NULL DEFAULT 0,
            sales_cash_cents INT NOT NULL DEFAULT 0,
            sales_pix_cents INT NOT NULL DEFAULT 0,
            sales_credit_cents INT NOT NULL DEFAULT 0,
            sales_debit_cents INT NOT NULL DEFAULT 0,
            sales_other_cents INT NOT NULL DEFAULT 0,
            total_suprimentos_cents INT NOT NULL DEFAULT 0,
            total_sangrias_cents INT NOT NULL DEFAULT 0,
            delivery_fee_cents INT NOT NULL DEFAULT 0,
            discount_cents INT NOT NULL DEFAULT 0,
            canceled_count INT NOT NULL DEFAULT 0,
            canceled_cents INT NOT NULL DEFAULT 0,
            opening_notes VARCHAR(255) NULL,
            closing_notes VARCHAR(500) NULL,
            opened_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            closed_at DATETIME NULL,
            INDEX idx_caixa_cliente_status (cliente_id, status),
            INDEX idx_caixa_cliente_opened (cliente_id, opened_at)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;

    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_caixa_movimentacoes (
            id INT AUTO_INCREMENT PRIMARY KEY,
            cliente_id INT NOT NULL,
            sessao_id INT NOT NULL,
            tipo VARCHAR(20) NOT NULL,
            valor_cents INT NOT NULL DEFAULT 0,
            motivo VARCHAR(255) NOT NULL DEFAULT '',
            created_by VARCHAR(120) NOT NULL DEFAULT '',
            created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            INDEX idx_caixa_mov_sessao (sessao_id)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;
}

#[derive(FromRow)]
struct CashSessionRow {
    id: i32,
    opened_by: String,
    closed_by: Option<String>,
    status: String,
    opening_balance_cents: i32,
    expected_cash_cents: i32,
    counted_cash_cents: i32,
    difference_cents: i32,
    sales_total_cents: i32,
    sales_count: i32,
    sales_cash_cents: i32,
    sales_pix_cents: i32,
    sales_credit_cents: i32,
    sales_debit_cents: i32,
    sales_other_cents: i32,
    total_suprimentos_cents: i32,
    total_sangrias_cents: i32,
    delivery_fee_cents: i32,
    discount_cents: i32,
    canceled_count: i32,
    canceled_cents: i32,
    opening_notes: Option<String>,
    closing_notes: Option<String>,
    opened_at: NaiveDateTime,
    closed_at: Option<NaiveDateTime>,
}

#[derive(Serialize)]
struct CashSessionDto {
    id: i32,
    opened_by: String,
    closed_by: String,
    status: String,
    opening_balance_cents: i32,
    expected_cash_cents: i32,
    counted_cash_cents: i32,
    difference_cents: i32,
    sales_total_cents: i32,
    sales_count: i32,
    sales_cash_cents: i32,
    sales_pix_cents: i32,
    sales_credit_cents: i32,
    sales_debit_cents: i32,
    sales_other_cents: i32,
    total_suprimentos_cents: i32,
    total_sangrias_cents: i32,
    delivery_fee_cents: i32,
    discount_cents: i32,
    canceled_count: i32,
    canceled_cents: i32,
    opening_notes: String,
    closing_notes: String,
    opened_at: String,
    closed_at: Option<String>,
}

impl From<CashSessionRow> for CashSessionDto {
    fn from(r: CashSessionRow) -> Self {
        Self {
            id: r.id,
            opened_by: r.opened_by,
            closed_by: r.closed_by.unwrap_or_default(),
            status: r.status,
            opening_balance_cents: r.opening_balance_cents,
            expected_cash_cents: r.expected_cash_cents,
            counted_cash_cents: r.counted_cash_cents,
            difference_cents: r.difference_cents,
            sales_total_cents: r.sales_total_cents,
            sales_count: r.sales_count,
            sales_cash_cents: r.sales_cash_cents,
            sales_pix_cents: r.sales_pix_cents,
            sales_credit_cents: r.sales_credit_cents,
            sales_debit_cents: r.sales_debit_cents,
            sales_other_cents: r.sales_other_cents,
            total_suprimentos_cents: r.total_suprimentos_cents,
            total_sangrias_cents: r.total_sangrias_cents,
            delivery_fee_cents: r.delivery_fee_cents,
            discount_cents: r.discount_cents,
            canceled_count: r.canceled_count,
            canceled_cents: r.canceled_cents,
            opening_notes: r.opening_notes.unwrap_or_default(),
            closing_notes: r.closing_notes.unwrap_or_default(),
            opened_at: r.opened_at.format("%d/%m/%Y %H:%M").to_string(),
            closed_at: r.closed_at.map(|d| d.format("%d/%m/%Y %H:%M").to_string()),
        }
    }
}

#[derive(FromRow)]
struct CashMovementRow {
    id: i32,
    tipo: String,
    valor_cents: i32,
    motivo: String,
    created_by: String,
    created_at: NaiveDateTime,
}

#[derive(Serialize)]
struct CashMovementDto {
    id: i32,
    tipo: String,
    valor_cents: i32,
    motivo: String,
    created_by: String,
    created_at: String,
}

#[derive(FromRow)]
struct OrderAggRow {
    status: i32,
    total_cents: i32,
    frete_cents: i32,
    desconto_cents: i32,
    meio_pagamento: String,
}

#[derive(Serialize, Default, Clone)]
struct LiveCashSummary {
    opening_balance_cents: i32,
    sales_total_cents: i32,
    sales_count: i32,
    sales_cash_cents: i32,
    sales_pix_cents: i32,
    sales_credit_cents: i32,
    sales_debit_cents: i32,
    sales_other_cents: i32,
    total_suprimentos_cents: i32,
    total_sangrias_cents: i32,
    delivery_fee_cents: i32,
    discount_cents: i32,
    canceled_count: i32,
    canceled_cents: i32,
    expected_cash_cents: i32,
}

async fn compute_live_summary(
    db: &MySqlPool,
    cliente_id: i32,
    session_id: i32,
    opening_balance_cents: i32,
    opened_at: NaiveDateTime,
) -> ApiResult<LiveCashSummary> {
    let orders = sqlx::query_as::<_, OrderAggRow>(
        r#"
        SELECT CAST(status AS SIGNED) AS status,
               CAST(COALESCE(total, 0) AS SIGNED) AS total_cents,
               CAST(COALESCE(frete, 0) AS SIGNED) AS frete_cents,
               CAST(COALESCE(desconto, 0) AS SIGNED) AS desconto_cents,
               LOWER(COALESCE(meio_pagamento, '')) AS meio_pagamento
        FROM deliv_pedidos
        WHERE cliente_id = ?
          AND data_pedido >= ?
          AND status != 7
        "#,
    )
    .bind(cliente_id)
    .bind(opened_at)
    .fetch_all(db)
    .await?;

    let mut summary = LiveCashSummary {
        opening_balance_cents,
        ..Default::default()
    };

    for o in orders {
        if o.status == 5 {
            summary.canceled_count += 1;
            summary.canceled_cents += o.total_cents.max(0);
            continue;
        }
        let val = o.total_cents.max(0);
        summary.sales_count += 1;
        summary.sales_total_cents += val;
        summary.delivery_fee_cents += o.frete_cents.max(0);
        summary.discount_cents += o.desconto_cents.max(0);

        let pm = o.meio_pagamento.trim();
        if pm.contains("dinheiro") || pm == "cash" {
            summary.sales_cash_cents += val;
        } else if pm.contains("pix") || pm.contains("picpay") {
            summary.sales_pix_cents += val;
        } else if pm.contains("debito") || pm.contains("débito") {
            summary.sales_debit_cents += val;
        } else if pm.contains("credito") || pm.contains("crédito") || pm.contains("cartao") || pm.contains("cartão") {
            summary.sales_credit_cents += val;
        } else {
            summary.sales_other_cents += val;
        }
    }

    let mov_totals: Vec<(String, i64)> = sqlx::query_as(
        r#"
        SELECT tipo, CAST(COALESCE(SUM(valor_cents), 0) AS SIGNED) AS total
        FROM deliv_caixa_movimentacoes
        WHERE cliente_id = ? AND sessao_id = ?
        GROUP BY tipo
        "#,
    )
    .bind(cliente_id)
    .bind(session_id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    for (tipo, total) in mov_totals {
        if tipo == "suprimento" {
            summary.total_suprimentos_cents = total as i32;
        } else if tipo == "sangria" {
            summary.total_sangrias_cents = total as i32;
        }
    }

    summary.expected_cash_cents = (summary.opening_balance_cents
        + summary.sales_cash_cents
        + summary.total_suprimentos_cents
        - summary.total_sangrias_cents)
        .max(0);

    Ok(summary)
}

async fn check_can_manage_cash(db: &MySqlPool, claims: &Claims) -> bool {
    let (_profile_name, perms) = get_user_access_context(db, claims.sub, &claims.role).await;
    perms.manage_cash_register
}

/// Fecha automaticamente qualquer caixa que ficou aberto de dias anteriores (virada de dia)
async fn auto_close_previous_day_sessions(db: &MySqlPool, cliente_id: i32) {
    let stale_rows = sqlx::query_as::<_, CashSessionRow>(
        r#"
        SELECT id, opened_by, closed_by, status,
               opening_balance_cents, expected_cash_cents, counted_cash_cents, difference_cents,
               sales_total_cents, sales_count, sales_cash_cents, sales_pix_cents,
               sales_credit_cents, sales_debit_cents, sales_other_cents,
               total_suprimentos_cents, total_sangrias_cents,
               delivery_fee_cents, discount_cents, canceled_count, canceled_cents,
               opening_notes, closing_notes, opened_at, closed_at
        FROM deliv_caixa_sessoes
        WHERE cliente_id = ? AND status = 'open' AND DATE(opened_at) < CURDATE()
        "#,
    )
    .bind(cliente_id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    for sess in stale_rows {
        if let Ok(summary) = compute_live_summary(
            db,
            cliente_id,
            sess.id,
            sess.opening_balance_cents,
            sess.opened_at,
        )
        .await
        {
            let _ = sqlx::query(
                r#"
                UPDATE deliv_caixa_sessoes
                SET status = 'closed',
                    closed_by = 'Fechamento Automático (Virada do Dia)',
                    closed_at = NOW(),
                    expected_cash_cents = ?,
                    counted_cash_cents = ?,
                    difference_cents = 0,
                    sales_total_cents = ?,
                    sales_count = ?,
                    sales_cash_cents = ?,
                    sales_pix_cents = ?,
                    sales_credit_cents = ?,
                    sales_debit_cents = ?,
                    sales_other_cents = ?,
                    total_suprimentos_cents = ?,
                    total_sangrias_cents = ?,
                    delivery_fee_cents = ?,
                    discount_cents = ?,
                    canceled_count = ?,
                    canceled_cents = ?,
                    closing_notes = 'Encerrado automaticamente na virada do dia.'
                WHERE id = ? AND cliente_id = ?
                "#,
            )
            .bind(summary.expected_cash_cents)
            .bind(summary.expected_cash_cents)
            .bind(summary.sales_total_cents)
            .bind(summary.sales_count)
            .bind(summary.sales_cash_cents)
            .bind(summary.sales_pix_cents)
            .bind(summary.sales_credit_cents)
            .bind(summary.sales_debit_cents)
            .bind(summary.sales_other_cents)
            .bind(summary.total_suprimentos_cents)
            .bind(summary.total_sangrias_cents)
            .bind(summary.delivery_fee_cents)
            .bind(summary.discount_cents)
            .bind(summary.canceled_count)
            .bind(summary.canceled_cents)
            .bind(sess.id)
            .bind(cliente_id)
            .execute(db)
            .await;
        }
    }
}

async fn get_current_cash_register(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Value>> {
    ensure_cash_register_tables(&state.db).await;
    auto_close_previous_day_sessions(&state.db, claims.cliente_id).await;
    let user_can_manage = check_can_manage_cash(&state.db, &claims).await;

    let open_row = sqlx::query_as::<_, CashSessionRow>(
        r#"
        SELECT id, opened_by, closed_by, status,
               opening_balance_cents, expected_cash_cents, counted_cash_cents, difference_cents,
               sales_total_cents, sales_count, sales_cash_cents, sales_pix_cents,
               sales_credit_cents, sales_debit_cents, sales_other_cents,
               total_suprimentos_cents, total_sangrias_cents,
               delivery_fee_cents, discount_cents, canceled_count, canceled_cents,
               opening_notes, closing_notes, opened_at, closed_at
        FROM deliv_caixa_sessoes
        WHERE cliente_id = ? AND status = 'open' AND DATE(opened_at) = CURDATE()
        ORDER BY id DESC
        LIMIT 1
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;

    let closed_today_row = if open_row.is_none() {
        sqlx::query_as::<_, CashSessionRow>(
            r#"
            SELECT id, opened_by, closed_by, status,
                   opening_balance_cents, expected_cash_cents, counted_cash_cents, difference_cents,
                   sales_total_cents, sales_count, sales_cash_cents, sales_pix_cents,
                   sales_credit_cents, sales_debit_cents, sales_other_cents,
                   total_suprimentos_cents, total_sangrias_cents,
                   delivery_fee_cents, discount_cents, canceled_count, canceled_cents,
                   opening_notes, closing_notes, opened_at, closed_at
            FROM deliv_caixa_sessoes
            WHERE cliente_id = ? AND status = 'closed' AND DATE(opened_at) = CURDATE()
            ORDER BY id DESC
            LIMIT 1
            "#,
        )
        .bind(claims.cliente_id)
        .fetch_optional(&state.db)
        .await
        .unwrap_or(None)
    } else {
        None
    };

    let can_open_today = open_row.is_none() && closed_today_row.is_none();
    let closed_today_session = closed_today_row.map(CashSessionDto::from);

    let (open_session, live_summary, movements) = if let Some(sess) = open_row {
        let summary = compute_live_summary(
            &state.db,
            claims.cliente_id,
            sess.id,
            sess.opening_balance_cents,
            sess.opened_at,
        )
        .await?;

        let mov_rows = sqlx::query_as::<_, CashMovementRow>(
            r#"
            SELECT id, tipo, valor_cents, motivo, created_by, created_at
            FROM deliv_caixa_movimentacoes
            WHERE cliente_id = ? AND sessao_id = ?
            ORDER BY id DESC
            "#,
        )
        .bind(claims.cliente_id)
        .bind(sess.id)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();

        let movs: Vec<CashMovementDto> = mov_rows
            .into_iter()
            .map(|m| CashMovementDto {
                id: m.id,
                tipo: m.tipo,
                valor_cents: m.valor_cents,
                motivo: m.motivo,
                created_by: m.created_by,
                created_at: m.created_at.format("%d/%m %H:%M").to_string(),
            })
            .collect();

        (Some(CashSessionDto::from(sess)), Some(summary), movs)
    } else {
        (None, None, vec![])
    };

    let hist_rows = sqlx::query_as::<_, CashSessionRow>(
        r#"
        SELECT id, opened_by, closed_by, status,
               opening_balance_cents, expected_cash_cents, counted_cash_cents, difference_cents,
               sales_total_cents, sales_count, sales_cash_cents, sales_pix_cents,
               sales_credit_cents, sales_debit_cents, sales_other_cents,
               total_suprimentos_cents, total_sangrias_cents,
               delivery_fee_cents, discount_cents, canceled_count, canceled_cents,
               opening_notes, closing_notes, opened_at, closed_at
        FROM deliv_caixa_sessoes
        WHERE cliente_id = ? AND status = 'closed'
        ORDER BY id DESC
        LIMIT 25
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let history: Vec<CashSessionDto> = hist_rows.into_iter().map(CashSessionDto::from).collect();

    Ok(Json(json!({
        "open_session": open_session,
        "closed_today_session": closed_today_session,
        "can_open_today": can_open_today,
        "user_can_manage": user_can_manage,
        "live_summary": live_summary,
        "movements": movements,
        "history": history,
    })))
}

#[derive(Deserialize)]
struct OpenCashPayload {
    opening_balance_cents: i32,
    opening_notes: Option<String>,
}

async fn open_cash_register(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<OpenCashPayload>,
) -> ApiResult<Json<Value>> {
    ensure_cash_register_tables(&state.db).await;
    auto_close_previous_day_sessions(&state.db, claims.cliente_id).await;

    if !check_can_manage_cash(&state.db, &claims).await {
        return Err(AppError::Forbidden(
            "Apenas perfis autorizados (Administrador, Gerente ou Financeiro) podem abrir o caixa."
                .into(),
        ));
    }

    let existing_open: Option<i32> = sqlx::query_scalar(
        "SELECT id FROM deliv_caixa_sessoes WHERE cliente_id = ? AND status = 'open' AND DATE(opened_at) = CURDATE() LIMIT 1",
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;

    if existing_open.is_some() {
        return Err(AppError::BadRequest(
            "O caixa de hoje já está aberto."
                .into(),
        ));
    }

    let already_closed_today: Option<i32> = sqlx::query_scalar(
        "SELECT id FROM deliv_caixa_sessoes WHERE cliente_id = ? AND status = 'closed' AND DATE(opened_at) = CURDATE() LIMIT 1",
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;

    if already_closed_today.is_some() {
        return Err(AppError::BadRequest(
            "O caixa de hoje já foi encerrado. Só é permitido abrir um novo caixa no início do próximo dia."
                .into(),
        ));
    }

    let opening_cents = p.opening_balance_cents.max(0);
    let notes = p.opening_notes.as_deref().unwrap_or("").trim();

    let res = sqlx::query(
        r#"
        INSERT INTO deliv_caixa_sessoes
            (cliente_id, opened_by, status, opening_balance_cents, expected_cash_cents, opening_notes, opened_at)
        VALUES (?, ?, 'open', ?, ?, ?, NOW())
        "#,
    )
    .bind(claims.cliente_id)
    .bind(&claims.username)
    .bind(opening_cents)
    .bind(opening_cents)
    .bind(notes)
    .execute(&state.db)
    .await?;

    Ok(Json(json!({
        "ok": true,
        "session_id": res.last_insert_id() as i32
    })))
}

#[derive(Deserialize)]
struct CashMovementPayload {
    tipo: String,
    valor_cents: i32,
    motivo: String,
}

async fn add_cash_movement(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<CashMovementPayload>,
) -> ApiResult<Json<Value>> {
    ensure_cash_register_tables(&state.db).await;

    if !check_can_manage_cash(&state.db, &claims).await {
        return Err(AppError::Forbidden(
            "Apenas perfis autorizados (Administrador, Gerente ou Financeiro) podem registrar sangrias ou suprimentos."
                .into(),
        ));
    }

    let tipo = p.tipo.trim().to_lowercase();
    if tipo != "suprimento" && tipo != "sangria" {
        return Err(AppError::BadRequest(
            "Tipo inválido: informe 'suprimento' ou 'sangria'.".into(),
        ));
    }
    if p.valor_cents <= 0 {
        return Err(AppError::BadRequest(
            "Informe um valor maior que R$ 0,00.".into(),
        ));
    }
    let motivo = p.motivo.trim();
    if motivo.is_empty() {
        return Err(AppError::BadRequest(
            "Informe o motivo da movimentação.".into(),
        ));
    }

    let sess_id: i32 = sqlx::query_scalar(
        "SELECT id FROM deliv_caixa_sessoes WHERE cliente_id = ? AND status = 'open' ORDER BY id DESC LIMIT 1",
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::BadRequest("Abra o caixa antes de registrar movimentações.".into()))?;

    sqlx::query(
        r#"
        INSERT INTO deliv_caixa_movimentacoes
            (cliente_id, sessao_id, tipo, valor_cents, motivo, created_by, created_at)
        VALUES (?, ?, ?, ?, ?, ?, NOW())
        "#,
    )
    .bind(claims.cliente_id)
    .bind(sess_id)
    .bind(&tipo)
    .bind(p.valor_cents)
    .bind(motivo)
    .bind(&claims.username)
    .execute(&state.db)
    .await?;

    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct CloseCashPayload {
    counted_cash_cents: i32,
    closing_notes: Option<String>,
}

async fn close_cash_register(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<CloseCashPayload>,
) -> ApiResult<Json<Value>> {
    ensure_cash_register_tables(&state.db).await;

    if !check_can_manage_cash(&state.db, &claims).await {
        return Err(AppError::Forbidden(
            "Apenas perfis autorizados (Administrador, Gerente ou Financeiro) podem fechar o caixa."
                .into(),
        ));
    }

    let open_sess = sqlx::query_as::<_, CashSessionRow>(
        r#"
        SELECT id, opened_by, closed_by, status,
               opening_balance_cents, expected_cash_cents, counted_cash_cents, difference_cents,
               sales_total_cents, sales_count, sales_cash_cents, sales_pix_cents,
               sales_credit_cents, sales_debit_cents, sales_other_cents,
               total_suprimentos_cents, total_sangrias_cents,
               delivery_fee_cents, discount_cents, canceled_count, canceled_cents,
               opening_notes, closing_notes, opened_at, closed_at
        FROM deliv_caixa_sessoes
        WHERE cliente_id = ? AND status = 'open'
        ORDER BY id DESC
        LIMIT 1
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::BadRequest("Não há caixa aberto para fechar.".into()))?;

    let summary = compute_live_summary(
        &state.db,
        claims.cliente_id,
        open_sess.id,
        open_sess.opening_balance_cents,
        open_sess.opened_at,
    )
    .await?;

    let counted = p.counted_cash_cents.max(0);
    let diff = counted - summary.expected_cash_cents;
    let notes = p.closing_notes.as_deref().unwrap_or("").trim();

    sqlx::query(
        r#"
        UPDATE deliv_caixa_sessoes
        SET status = 'closed',
            closed_by = ?,
            closed_at = NOW(),
            expected_cash_cents = ?,
            counted_cash_cents = ?,
            difference_cents = ?,
            sales_total_cents = ?,
            sales_count = ?,
            sales_cash_cents = ?,
            sales_pix_cents = ?,
            sales_credit_cents = ?,
            sales_debit_cents = ?,
            sales_other_cents = ?,
            total_suprimentos_cents = ?,
            total_sangrias_cents = ?,
            delivery_fee_cents = ?,
            discount_cents = ?,
            canceled_count = ?,
            canceled_cents = ?,
            closing_notes = ?
        WHERE id = ? AND cliente_id = ?
        "#,
    )
    .bind(&claims.username)
    .bind(summary.expected_cash_cents)
    .bind(counted)
    .bind(diff)
    .bind(summary.sales_total_cents)
    .bind(summary.sales_count)
    .bind(summary.sales_cash_cents)
    .bind(summary.sales_pix_cents)
    .bind(summary.sales_credit_cents)
    .bind(summary.sales_debit_cents)
    .bind(summary.sales_other_cents)
    .bind(summary.total_suprimentos_cents)
    .bind(summary.total_sangrias_cents)
    .bind(summary.delivery_fee_cents)
    .bind(summary.discount_cents)
    .bind(summary.canceled_count)
    .bind(summary.canceled_cents)
    .bind(notes)
    .bind(open_sess.id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    let closed_row = sqlx::query_as::<_, CashSessionRow>(
        r#"
        SELECT id, opened_by, closed_by, status,
               opening_balance_cents, expected_cash_cents, counted_cash_cents, difference_cents,
               sales_total_cents, sales_count, sales_cash_cents, sales_pix_cents,
               sales_credit_cents, sales_debit_cents, sales_other_cents,
               total_suprimentos_cents, total_sangrias_cents,
               delivery_fee_cents, discount_cents, canceled_count, canceled_cents,
               opening_notes, closing_notes, opened_at, closed_at
        FROM deliv_caixa_sessoes
        WHERE id = ?
        LIMIT 1
        "#,
    )
    .bind(open_sess.id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(json!({
        "ok": true,
        "closed_session": CashSessionDto::from(closed_row)
    })))
}
