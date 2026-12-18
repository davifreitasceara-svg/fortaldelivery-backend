use axum::{
    extract::{Path, Query, State},
    routing::{get, patch, post},
    Json, Router,
};
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::FromRow;

use crate::{
    auth::Claims,
    error::{ApiResult, AppError},
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/orders", get(list_orders))
        .route("/orders/reset-sequence", post(reset_sequence))
        .route("/orders/{pedido_num}/status", patch(update_status))
        .route("/orders/{pedido_num}/driver", patch(assign_driver))
        .route("/orders/{pedido_num}/fee", patch(update_fee))
        .route("/orders/{pedido_num}/coupon", patch(apply_coupon))
        .route("/drivers", get(list_drivers))
        .route("/statuses", get(list_statuses))
        .route("/store-flags", get(get_store_flags).patch(update_store_flags))
        .route("/users/{user_id}/coords", patch(save_user_coords))
}

#[derive(Deserialize)]
struct OrdersQuery {
    include_finished: Option<bool>,
    scope: Option<String>,
    date: Option<String>,
    month: Option<String>,
}

#[derive(FromRow)]
struct OrderRow {
    pedido_num: i32,
    pedido_sequencial: i32,
    cliente_id: i32,
    user_id: i32,
    entregador_id: Option<i32>,
    total: i32,
    desconto: i32,
    frete: i32,
    valor_corrida: i32,
    cupom: Option<String>,
    meio_pagamento: String,
    tipo_entrega: String,
    dados_entrega: Option<String>,
    troco: Option<String>,
    pedido: Option<String>,
    status: i32,
    data_pedido: NaiveDateTime,
    rastreio: Option<String>,
    nome_retirada: Option<String>,
    status_descr: String,
    customer_name: String,
    customer_phone: String,
    customer_lat: Option<String>,
    customer_lng: Option<String>,
    driver_name: Option<String>,
}

#[derive(Serialize)]
struct OrderDto {
    pedido_num: i32,
    pedido_sequencial: i32,
    cliente_id: i32,
    user_id: i32,
    entregador_id: Option<i32>,
    total_cents: i32,
    desconto_cents: i32,
    frete_cents: i32,
    valor_corrida_cents: i32,
    cupom: String,
    meio_pagamento: String,
    tipo_entrega: String,
    dados_entrega: Value,
    troco: String,
    items: Value,
    status: i32,
    status_descr: String,
    data_pedido: String,
    rastreio: String,
    nome_retirada: Option<String>,
    customer_name: String,
    customer_phone: String,
    customer_lat: String,
    customer_lng: String,
    driver_name: Option<String>,
}

async fn list_orders(
    State(state): State<AppState>,
    claims: Claims,
    Query(query): Query<OrdersQuery>,
) -> ApiResult<Json<Vec<OrderDto>>> {
    let include_finished = query.include_finished.unwrap_or(false);
    let scope = query.scope.as_deref().unwrap_or("today");

    let mut extra_bind: Option<String> = None;
    let (where_date, limit_num) = match scope {
        "all" => ("", 300),
        "week" => ("AND dp.data_pedido >= DATE_SUB(CURDATE(), INTERVAL 6 DAY)", 300),
        "month" => {
            if let Some(m) = query.month.as_deref().map(str::trim).filter(|s| s.len() == 7) {
                extra_bind = Some(m.to_string());
                ("AND DATE_FORMAT(dp.data_pedido, '%Y-%m') = ?", 500)
            } else {
                ("AND YEAR(dp.data_pedido) = YEAR(CURDATE()) AND MONTH(dp.data_pedido) = MONTH(CURDATE())", 500)
            }
        }
        "day" => {
            if let Some(d) = query.date.as_deref().map(str::trim).filter(|s| s.len() == 10) {
                extra_bind = Some(d.to_string());
                ("AND DATE(dp.data_pedido) = ?", 300)
            } else {
                ("AND DATE(dp.data_pedido) = CURDATE()", 200)
            }
        }
        _ => (
            "AND (DATE(dp.data_pedido) = CURDATE() OR (dp.status IN (1, 2, 7, 8, 12) AND (dp.tipo_entrega = 'mesa' OR dp.dados_entrega LIKE '%\"agendado\":true%')))",
            250,
        ),
    };

    let where_status = if include_finished {
        ""
    } else {
        "AND (dp.status IN (1, 2, 3, 4, 5, 6, 7, 8, 11, 12))"
    };

    let sql = format!(
        r#"
        SELECT dp.pedido_num, dp.pedido_sequencial, dp.cliente_id, dp.user_id, dp.entregador_id,
               CAST(dp.total AS SIGNED) AS total,
               CAST(dp.desconto AS SIGNED) AS desconto,
               CAST(dp.frete AS SIGNED) AS frete,
               CAST(dp.valor_corrida AS SIGNED) AS valor_corrida,
               dp.cupom, dp.meio_pagamento, dp.tipo_entrega, dp.dados_entrega, dp.troco,
               dp.pedido, dp.status, dp.data_pedido, dp.rastreio, dp.nome_retirada,
               ds.status_descr,
               du.nome AS customer_name, du.celular AS customer_phone,
               du.lat AS customer_lat, du.lng AS customer_lng,
               de.nome AS driver_name
        FROM deliv_pedidos AS dp
        JOIN deliv_status AS ds ON ds.id = dp.status
        JOIN deliv_user AS du ON du.id = dp.user_id
        LEFT JOIN deliv_entregadores AS de ON de.id = dp.entregador_id
        WHERE dp.cliente_id = ? {where_date} {where_status}
          AND NOT (LOWER(dp.meio_pagamento) IN ('pix_online', 'cartao_online') AND dp.status = 7)
        ORDER BY dp.data_pedido DESC
        LIMIT {limit_num}
        "#
    );

    let mut q = sqlx::query_as::<_, OrderRow>(&sql).bind(claims.cliente_id);
    if let Some(val) = extra_bind {
        q = q.bind(val);
    }
    let rows = q.fetch_all(&state.db).await?;

    let dtos = rows
        .into_iter()
        .map(|r| {
            let items: Value = r
                .pedido
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_else(|| Value::Array(vec![]));
            let dados_entrega: Value = r
                .dados_entrega
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or(Value::Null);

            OrderDto {
                pedido_num: r.pedido_num,
                pedido_sequencial: r.pedido_sequencial,
                cliente_id: r.cliente_id,
                user_id: r.user_id,
                entregador_id: r.entregador_id,
                total_cents: r.total,
                desconto_cents: r.desconto,
                frete_cents: r.frete,
                valor_corrida_cents: r.valor_corrida,
                cupom: r.cupom.unwrap_or_default(),
                meio_pagamento: r.meio_pagamento,
                tipo_entrega: r.tipo_entrega,
                dados_entrega,
                troco: r.troco.unwrap_or_default(),
                items,
                status: r.status,
                status_descr: r.status_descr,
                data_pedido: r.data_pedido.format("%Y-%m-%d %H:%M:%S").to_string(),
                rastreio: r.rastreio.unwrap_or_default(),
                nome_retirada: r.nome_retirada,
                customer_name: r.customer_name,
                customer_phone: r.customer_phone,
                customer_lat: r.customer_lat.unwrap_or_default(),
                customer_lng: r.customer_lng.unwrap_or_default(),
                driver_name: r.driver_name,
            }
        })
        .collect();

    Ok(Json(dtos))
}

async fn reset_sequence(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<serde_json::Value>> {
    let exists: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM deliv_sequencial_pedidos WHERE seq_cliente_id = ?",
    )
    .bind(claims.cliente_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);

    if exists > 0 {
        sqlx::query("UPDATE deliv_sequencial_pedidos SET seq_atual = 1 WHERE seq_cliente_id = ?")
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await?;
    } else {
        sqlx::query("INSERT INTO deliv_sequencial_pedidos (seq_cliente_id, seq_atual) VALUES (?, 1)")
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await?;
    }

    Ok(Json(serde_json::json!({
        "ok": true,
        "next_seq": 1
    })))
}

#[derive(Deserialize)]
struct UpdateStatusRequest {
    status: i32,
    entregador_id: Option<i32>,
    valor_corrida_cents: Option<i32>,
    motivo: Option<String>,
    security_pin: Option<String>,
}

async fn update_status(
    State(state): State<AppState>,
    claims: Claims,
    Path(pedido_num): Path<i32>,
    Json(payload): Json<UpdateStatusRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let existing_driver: Option<Option<i32>> = sqlx::query_scalar(
        "SELECT entregador_id FROM deliv_pedidos WHERE pedido_num = ? AND cliente_id = ? LIMIT 1",
    )
    .bind(pedido_num)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;

    let Some(current_driver_id) = existing_driver else {
        return Err(AppError::NotFound("Pedido não encontrado".into()));
    };

    // Proteção antifraude: exige senha de segurança para cancelar/excluir pedido
    if payload.status == 5 {
        let seq: i32 = sqlx::query_scalar(
            "SELECT COALESCE(pedido_sequencial, pedido_num) FROM deliv_pedidos WHERE pedido_num = ? AND cliente_id = ? LIMIT 1",
        )
        .bind(pedido_num)
        .bind(claims.cliente_id)
        .fetch_optional(&state.db)
        .await?
        .unwrap_or(pedido_num);
        let target_label = format!("Pedido #{seq}");
        let detail = payload
            .motivo
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(|m| format!("Cancelamento de pedido · Motivo: {m}"))
            .unwrap_or_else(|| "Cancelamento / exclusão de pedido".to_string());

        crate::routes::cadastros::verify_action_pin(
            &state.db,
            claims.cliente_id,
            claims.sub,
            "cancel_order",
            payload.security_pin.as_deref(),
            &target_label,
            &detail,
        )
        .await?;
    }

    let effective_driver_id = payload.entregador_id.or(current_driver_id);

    if let Some(did) = payload.entregador_id {
        if let Some(fee) = payload.valor_corrida_cents {
            sqlx::query(
                "UPDATE deliv_pedidos SET status = ?, entregador_id = ?, valor_corrida = ? WHERE pedido_num = ? AND cliente_id = ?",
            )
            .bind(payload.status)
            .bind(did)
            .bind(fee.max(0))
            .bind(pedido_num)
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await?;
        } else {
            sqlx::query(
                "UPDATE deliv_pedidos SET status = ?, entregador_id = ? WHERE pedido_num = ? AND cliente_id = ?",
            )
            .bind(payload.status)
            .bind(did)
            .bind(pedido_num)
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await?;
        }
    } else {
        sqlx::query(
            "UPDATE deliv_pedidos SET status = ? WHERE pedido_num = ? AND cliente_id = ?",
        )
        .bind(payload.status)
        .bind(pedido_num)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    }

    sqlx::query("INSERT INTO deliv_pedidos_eventos (pedido_num, status) VALUES (?, ?)")
        .bind(pedido_num)
        .bind(payload.status)
        .execute(&state.db)
        .await?;

    // Se cancelado com motivo, persiste o motivo no JSON dados_entrega (sem exigir migração de schema)
    if payload.status == 5 {
        if let Some(motivo) = payload.motivo.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
            let current_dados: Option<Option<String>> = sqlx::query_scalar(
                "SELECT dados_entrega FROM deliv_pedidos WHERE pedido_num = ? AND cliente_id = ? LIMIT 1",
            )
            .bind(pedido_num)
            .bind(claims.cliente_id)
            .fetch_optional(&state.db)
            .await?;

            let mut json_val: Value = current_dados
                .flatten()
                .and_then(|raw| serde_json::from_str(&raw).ok())
                .filter(|v: &Value| v.is_object())
                .unwrap_or_else(|| serde_json::json!({}));

            if let Some(obj) = json_val.as_object_mut() {
                obj.insert(
                    "motivo_cancelamento".to_string(),
                    Value::String(motivo.to_string()),
                );
            }

            if let Ok(serialized) = serde_json::to_string(&json_val) {
                let _ = sqlx::query(
                    "UPDATE deliv_pedidos SET dados_entrega = ? WHERE pedido_num = ? AND cliente_id = ?",
                )
                .bind(serialized)
                .bind(pedido_num)
                .bind(claims.cliente_id)
                .execute(&state.db)
                .await;
            }
        }
    }

    // Sincronização automática do status do entregador na frota
    let mut driver_status_updated: Option<&str> = None;
    if let Some(did) = effective_driver_id {
        if payload.status == 3 || payload.status == 11 {
            sqlx::query(
                "UPDATE deliv_entregadores SET status = 'EM VIAGEM' WHERE id = ? AND cliente_id = ?",
            )
            .bind(did)
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await?;
            // Marca automaticamente na escala de hoje que o motoboy trabalhou (sem sobrescrever exceção manual)
            let _ = sqlx::query(
                "INSERT IGNORE INTO deliv_entregadores_escala (cliente_id, entregador_id, data_escala, status, diaria_cents, hora_extra_cents, obs) VALUES (?, ?, CURDATE(), 'TRABALHOU', 0, 0, NULL)",
            )
            .bind(claims.cliente_id)
            .bind(did)
            .execute(&state.db)
            .await;
            driver_status_updated = Some("EM VIAGEM");
        } else if payload.status == 4 || payload.status == 5 || payload.status == 6 {
            let active_routes: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM deliv_pedidos WHERE cliente_id = ? AND entregador_id = ? AND pedido_num != ? AND status IN (3, 11)",
            )
            .bind(claims.cliente_id)
            .bind(did)
            .bind(pedido_num)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);

            if active_routes == 0 {
                sqlx::query(
                    "UPDATE deliv_entregadores SET status = 'DISPONIVEL' WHERE id = ? AND cliente_id = ? AND status = 'EM VIAGEM'",
                )
                .bind(did)
                .bind(claims.cliente_id)
                .execute(&state.db)
                .await?;
                driver_status_updated = Some("DISPONIVEL");
            }
        }
    }

    // Sincroniza mudança de status com o iFood e Chatbot WhatsApp em segundo plano
    let db_ifood = state.db.clone();
    let cid_ifood = claims.cliente_id;
    let status_ifood = payload.status;
    let motivo_ifood = payload.motivo.clone();
    tokio::spawn(async move {
        crate::routes::ifood::sync_order_status_to_ifood(
            db_ifood.clone(),
            cid_ifood,
            pedido_num,
            status_ifood,
            motivo_ifood,
        )
        .await;
        crate::routes::chatbot::notify_order_status_whatsapp(
            db_ifood,
            cid_ifood,
            pedido_num,
            status_ifood,
        )
        .await;
    });

    Ok(Json(serde_json::json!({
        "ok": true,
        "pedido_num": pedido_num,
        "status": payload.status,
        "entregador_id": effective_driver_id,
        "driver_status": driver_status_updated
    })))
}

#[derive(Deserialize)]
struct AssignDriverRequest {
    entregador_id: Option<i32>,
}

async fn assign_driver(
    State(state): State<AppState>,
    claims: Claims,
    Path(pedido_num): Path<i32>,
    Json(payload): Json<AssignDriverRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let res = sqlx::query(
        "UPDATE deliv_pedidos SET entregador_id = ? WHERE pedido_num = ? AND cliente_id = ?",
    )
    .bind(payload.entregador_id)
    .bind(pedido_num)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Pedido nÃ£o encontrado".into()));
    }

    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct UpdateFeeRequest {
    frete_cents: i32,
}

#[derive(FromRow)]
struct FeeTotalRow {
    total: i32,
    frete: i32,
}

async fn update_fee(
    State(state): State<AppState>,
    claims: Claims,
    Path(pedido_num): Path<i32>,
    Json(payload): Json<UpdateFeeRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let current = sqlx::query_as::<_, FeeTotalRow>(
        "SELECT CAST(total AS SIGNED) AS total, CAST(frete AS SIGNED) AS frete FROM deliv_pedidos WHERE pedido_num = ? AND cliente_id = ? LIMIT 1",
    )
    .bind(pedido_num)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Pedido nÃ£o encontrado".into()))?;

    let new_frete = payload.frete_cents.max(0);
    let new_total = (current.total - current.frete + new_frete).max(0);

    sqlx::query("UPDATE deliv_pedidos SET frete = ?, total = ? WHERE pedido_num = ? AND cliente_id = ?")
        .bind(new_frete)
        .bind(new_total)
        .bind(pedido_num)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;

    Ok(Json(serde_json::json!({
        "ok": true,
        "frete_cents": new_frete,
        "total_cents": new_total
    })))
}

#[derive(Deserialize)]
struct ApplyCouponRequest {
    cupom: String,
}

#[derive(FromRow)]
struct CouponLookupRow {
    cupom_desconto: i32,
    cupom_data_ate: Option<chrono::NaiveDate>,
}

#[derive(FromRow)]
struct OrderTotalsRow {
    total: i32,
    frete: i32,
    desconto: i32,
}

async fn apply_coupon(
    State(state): State<AppState>,
    claims: Claims,
    Path(pedido_num): Path<i32>,
    Json(payload): Json<ApplyCouponRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let code = payload.cupom.trim().to_uppercase();
    if code.is_empty() {
        return Err(AppError::BadRequest("Informe o cÃ³digo do cupom".into()));
    }

    let coupon = sqlx::query_as::<_, CouponLookupRow>(
        "SELECT CAST(cupom_desconto AS SIGNED) AS cupom_desconto, cupom_data_ate FROM deliv_cupom WHERE cupom_cliente_id = ? AND UPPER(cupom_codigo) = ? LIMIT 1",
    )
    .bind(claims.cliente_id)
    .bind(&code)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::BadRequest("Cupom nÃ£o encontrado".into()))?;

    let today = chrono::Local::now().date_naive();
    if let Some(exp) = coupon.cupom_data_ate {
        if today > exp {
            return Err(AppError::BadRequest(format!(
                "Cupom expirado em {}",
                exp.format("%d/%m/%Y")
            )));
        }
    }

    let ord = sqlx::query_as::<_, OrderTotalsRow>(
        "SELECT CAST(total AS SIGNED) AS total, CAST(frete AS SIGNED) AS frete, CAST(desconto AS SIGNED) AS desconto FROM deliv_pedidos WHERE pedido_num = ? AND cliente_id = ? LIMIT 1",
    )
    .bind(pedido_num)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Pedido nÃ£o encontrado".into()))?;

    // Recover original items subtotal before previous discount and delivery fee
    let subtotal_cents = (ord.total + ord.desconto - ord.frete).max(0);
    // cupom_desconto is stored in basis points (1000 = 10.00%)
    let discount_cents =
        ((subtotal_cents as f64) * (coupon.cupom_desconto as f64) / 10000.0).round() as i32;
    let new_total = (subtotal_cents - discount_cents + ord.frete).max(0);

    sqlx::query(
        "UPDATE deliv_pedidos SET cupom = ?, desconto = ?, total = ? WHERE pedido_num = ? AND cliente_id = ?",
    )
    .bind(&code)
    .bind(discount_cents)
    .bind(new_total)
    .bind(pedido_num)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    Ok(Json(serde_json::json!({
        "ok": true,
        "cupom": code,
        "percent_bps": coupon.cupom_desconto,
        "desconto_cents": discount_cents,
        "total_cents": new_total
    })))
}

#[derive(FromRow)]
struct DriverBaseRow {
    id: i32,
    nome: String,
    celular: Option<String>,
    status: String,
    capacidade_bag: i32,
}

#[derive(Serialize)]
struct DriverDto {
    id: i32,
    nome: String,
    celular: Option<String>,
    status: String,
    capacidade_bag: i32,
    active_orders_count: i32,
    active_items_count: i32,
    rotas_hoje: i32,
}

fn count_items_in_order_json(raw: Option<&str>) -> i32 {
    let Some(s) = raw else { return 0 };
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(s) else {
        return 0;
    };
    arr.iter()
        .map(|it| it.get("prd_qtd").and_then(|v| v.as_i64()).unwrap_or(1).max(1) as i32)
        .sum()
}

async fn list_drivers(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<DriverDto>>> {
    let rows = sqlx::query_as::<_, DriverBaseRow>(
        "SELECT id, nome, celular, status, CAST(COALESCE(capacidade_bag, 3) AS SIGNED) AS capacidade_bag FROM deliv_entregadores WHERE cliente_id = ? AND status NOT IN ('DESATIVADO', 'SUSPENSO') ORDER BY nome ASC",
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    let active_orders: Vec<(i32, Option<String>)> = sqlx::query_as(
        "SELECT entregador_id, pedido FROM deliv_pedidos WHERE cliente_id = ? AND entregador_id IS NOT NULL AND status IN (3, 11)",
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let today_routes: Vec<(i32, i32)> = sqlx::query_as(
        "SELECT entregador_id, CAST(COUNT(*) AS SIGNED) FROM deliv_pedidos WHERE cliente_id = ? AND entregador_id IS NOT NULL AND DATE(data_pedido) = CURDATE() AND status IN (3, 4, 6, 11) GROUP BY entregador_id",
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let mut orders_map = std::collections::HashMap::<i32, i32>::new();
    let mut items_map = std::collections::HashMap::<i32, i32>::new();
    for (did, ped_json) in active_orders {
        *orders_map.entry(did).or_insert(0) += 1;
        *items_map.entry(did).or_insert(0) += count_items_in_order_json(ped_json.as_deref());
    }
    let today_map: std::collections::HashMap<i32, i32> = today_routes.into_iter().collect();

    let out = rows
        .into_iter()
        .map(|r| {
            let cap = r.capacidade_bag.max(1);
            DriverDto {
                active_orders_count: *orders_map.get(&r.id).unwrap_or(&0),
                active_items_count: *items_map.get(&r.id).unwrap_or(&0),
                rotas_hoje: *today_map.get(&r.id).unwrap_or(&0),
                id: r.id,
                nome: r.nome,
                celular: r.celular,
                status: r.status,
                capacidade_bag: cap,
            }
        })
        .collect();

    Ok(Json(out))
}

#[derive(FromRow, Serialize)]
struct StatusDto {
    id: i32,
    status_descr: String,
}

async fn list_statuses(
    State(state): State<AppState>,
    _claims: Claims,
) -> ApiResult<Json<Vec<StatusDto>>> {
    let rows = sqlx::query_as::<_, StatusDto>("SELECT id, status_descr FROM deliv_status ORDER BY id ASC")
        .fetch_all(&state.db)
        .await?;
    Ok(Json(rows))
}

#[derive(FromRow, Serialize)]
struct StoreFlagsDto {
    status_alerta: i32,
    status_impressao: i32,
}

#[derive(Deserialize)]
struct UpdateStoreFlagsPayload {
    status_alerta: Option<i32>,
    status_impressao: Option<i32>,
}

async fn get_store_flags(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<StoreFlagsDto>> {
    let row = sqlx::query_as::<_, StoreFlagsDto>(
        "SELECT status_alerta, status_impressao FROM deliv_cliente WHERE id = ? LIMIT 1",
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .unwrap_or(StoreFlagsDto {
        status_alerta: 1,
        status_impressao: 0,
    });
    Ok(Json(row))
}

async fn update_store_flags(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<UpdateStoreFlagsPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    if let Some(a) = p.status_alerta {
        sqlx::query("UPDATE deliv_cliente SET status_alerta = ? WHERE id = ?")
            .bind(a)
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await?;
    }
    if let Some(i) = p.status_impressao {
        sqlx::query("UPDATE deliv_cliente SET status_impressao = ? WHERE id = ?")
            .bind(i)
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await?;
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct UserCoordsPayload {
    lat: String,
    lng: String,
}

async fn save_user_coords(
    State(state): State<AppState>,
    claims: Claims,
    Path(user_id): Path<i32>,
    Json(p): Json<UserCoordsPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query("UPDATE deliv_user SET lat = ?, lng = ? WHERE id = ? AND cliente_id = ?")
        .bind(&p.lat)
        .bind(&p.lng)
        .bind(user_id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}
