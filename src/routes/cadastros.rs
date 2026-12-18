use axum::{
    extract::{Path, State},
    routing::{delete, get, patch, post, put},
    Json, Router,
};
use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::FromRow;

use crate::{
    auth::{md5_hex, Claims},
    error::{ApiResult, AppError},
    routes::access::{record_audit_log, require_permission},
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        // Cupons
        .route("/coupons", get(list_coupons).post(create_coupon))
        .route("/coupons/{id}", delete(delete_coupon))
        // Entregadores
        .route("/drivers-all", get(list_all_drivers).post(create_driver))
        .route("/drivers/{id}", put(update_driver))
        .route("/drivers/{id}/status", patch(toggle_driver_status))
        // Mesas
        .route("/tables", get(list_tables).post(create_table))
        .route("/tables/{id}", delete(delete_table))
        .route(
            "/tables/{id}/items",
            post(add_table_items).put(update_table_items),
        )
        .route("/tables/{id}/close", post(close_table_comanda))
        .route("/tables/{id}/transfer", post(transfer_table_comanda))
        // Minha Empresa
        .route("/company", get(get_company).put(update_company))
        .route("/company/coords", patch(update_company_coords))
        .route("/company/media", axum::routing::post(upload_company_media))
        .route("/company/theme", get(get_company_theme).put(update_company_theme))
        // Vendedores
        .route("/sellers", get(list_sellers).post(create_seller))
        .route("/sellers/{id}", put(update_seller).delete(delete_seller))
        // Segurança & Antifraude (Cofre independente + Recuperação + Operadores)
        .route("/security", get(get_security_config).put(update_security_config))
        .route("/security/setup-vault", post(setup_security_vault))
        .route("/security/unlock", post(unlock_security_vault))
        .route("/security/recover", post(recover_security_vault))
        .route("/security/operators", post(create_security_operator))
        .route(
            "/security/operators/{id}",
            put(update_security_operator).delete(delete_security_operator),
        )
        .route("/security/verify", post(verify_security_pin_route))
        // Master: Gestão de Clientes
        .route("/master/clients", get(master_list_clients).post(master_create_client))
        .route("/master/clients/{id}/toggle", patch(master_toggle_client))
        .route(
            "/master/clients/{id}/reset-security",
            post(master_reset_client_security),
        )
}

// ---------------- CUPONS ----------------
#[derive(FromRow)]
struct CouponRow {
    cupom_id: i32,
    cupom_codigo: String,
    cupom_desconto: i32,
    cupom_data_ate: Option<NaiveDate>,
}

#[derive(Serialize)]
struct CouponDto {
    cupom_id: i32,
    cupom_codigo: String,
    cupom_desconto: i32,
    cupom_data_ate: String,
}

#[derive(Deserialize)]
struct CouponPayload {
    cupom_codigo: String,
    cupom_desconto: i32,
    cupom_data_ate: String,
}

async fn list_coupons(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<CouponDto>>> {
    let rows = sqlx::query_as::<_, CouponRow>(
        "SELECT cupom_id, cupom_codigo, CAST(cupom_desconto AS SIGNED) AS cupom_desconto, cupom_data_ate FROM deliv_cupom WHERE cupom_cliente_id = ? ORDER BY cupom_id DESC",
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(
        rows.into_iter()
            .map(|r| CouponDto {
                cupom_id: r.cupom_id,
                cupom_codigo: r.cupom_codigo,
                cupom_desconto: r.cupom_desconto,
                cupom_data_ate: r
                    .cupom_data_ate
                    .map(|d| d.format("%Y-%m-%d").to_string())
                    .unwrap_or_default(),
            })
            .collect(),
    ))
}

async fn create_coupon(
    State(state): State<AppState>,
    claims: Claims,
    Json(payload): Json<CouponPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    require_permission(
        &state.db,
        &claims,
        |p| p.manage_coupons,
        "Seu perfil não tem permissão para criar cupons ou conceder descontos.",
    )
    .await?;
    let code = payload.cupom_codigo.trim().to_uppercase();
    if code.is_empty() {
        return Err(AppError::BadRequest("Informe o código do cupom".into()));
    }
    if payload.cupom_desconto <= 0 || payload.cupom_desconto > 10000 {
        return Err(AppError::BadRequest(
            "O desconto deve ser entre 0,01% e 100,00%".into(),
        ));
    }

    let valid_until = if payload.cupom_data_ate.trim().is_empty() {
        None
    } else {
        let parsed = NaiveDate::parse_from_str(payload.cupom_data_ate.trim(), "%Y-%m-%d")
            .map_err(|_| AppError::BadRequest("Data de validade inválida".into()))?;
        let today = chrono::Local::now().date_naive();
        if parsed < today {
            return Err(AppError::BadRequest(
                "A data de validade não pode ser anterior a hoje".into(),
            ));
        }
        Some(parsed.format("%Y-%m-%d").to_string())
    };

    let exists: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM deliv_cupom WHERE cupom_cliente_id = ? AND UPPER(cupom_codigo) = ?",
    )
    .bind(claims.cliente_id)
    .bind(&code)
    .fetch_one(&state.db)
    .await?;

    if exists > 0 {
        return Err(AppError::BadRequest(format!(
            "O cupom '{}' já está cadastrado",
            code
        )));
    }

    let res = sqlx::query(
        "INSERT INTO deliv_cupom (cupom_cliente_id, cupom_codigo, cupom_desconto, cupom_data_ate) VALUES (?, ?, ?, ?)",
    )
    .bind(claims.cliente_id)
    .bind(&code)
    .bind(payload.cupom_desconto)
    .bind(valid_until)
    .execute(&state.db)
    .await?;

    let new_id = res.last_insert_id();
    let pct_str = format!("{:.2}%", payload.cupom_desconto as f64 / 100.0).replace('.', ",");
    record_audit_log(
        &state.db,
        &claims,
        "cupons",
        "criar",
        new_id,
        &code,
        &format!("Cupom '{}' criado com {} de desconto", code, pct_str),
    )
    .await;

    Ok(Json(serde_json::json!({ "cupom_id": new_id })))
}

async fn delete_coupon(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
) -> ApiResult<Json<serde_json::Value>> {
    require_permission(
        &state.db,
        &claims,
        |p| p.manage_coupons,
        "Seu perfil não tem permissão para excluir cupons.",
    )
    .await?;
    let code: Option<String> = sqlx::query_scalar(
        "SELECT cupom_codigo FROM deliv_cupom WHERE cupom_id = ? AND cupom_cliente_id = ? LIMIT 1",
    )
    .bind(id)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;
    sqlx::query("DELETE FROM deliv_cupom WHERE cupom_id = ? AND cupom_cliente_id = ?")
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    record_audit_log(
        &state.db,
        &claims,
        "cupons",
        "excluir",
        id,
        code.as_deref().unwrap_or("Cupom"),
        &format!("Cupom '{}' excluído", code.as_deref().unwrap_or("")),
    )
    .await;
    Ok(Json(serde_json::json!({ "ok": true })))
}

// ---------------- ENTREGADORES ----------------
#[derive(FromRow)]
struct DriverFullRow {
    id: i32,
    nome: String,
    cpf: Option<String>,
    celular: Option<String>,
    veiculo: Option<String>,
    placa: Option<String>,
    status: String,
    capacidade_bag: i32,
}

#[derive(Serialize)]
struct DriverFullDto {
    id: i32,
    nome: String,
    cpf: Option<String>,
    celular: Option<String>,
    veiculo: Option<String>,
    placa: Option<String>,
    status: String,
    capacidade_bag: i32,
    active_orders_count: i32,
    active_items_count: i32,
    rotas_hoje: i32,
}

#[derive(Deserialize)]
struct DriverPayload {
    nome: String,
    cpf: Option<String>,
    celular: Option<String>,
    veiculo: Option<String>,
    placa: Option<String>,
    status: Option<String>,
    capacidade_bag: Option<i32>,
}

fn count_food_items(raw: Option<&str>) -> i32 {
    let Some(s) = raw else { return 0 };
    let Ok(serde_json::Value::Array(arr)) = serde_json::from_str::<serde_json::Value>(s) else {
        return 0;
    };
    arr.iter()
        .map(|it| it.get("prd_qtd").and_then(|v| v.as_i64()).unwrap_or(1).max(1) as i32)
        .sum()
}

async fn list_all_drivers(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<DriverFullDto>>> {
    let rows = sqlx::query_as::<_, DriverFullRow>(
        "SELECT id, nome, cpf, celular, veiculo, placa, status, CAST(COALESCE(capacidade_bag, 3) AS SIGNED) AS capacidade_bag FROM deliv_entregadores WHERE cliente_id = ? ORDER BY FIELD(status, 'DISPONIVEL', 'ATIVO', 'EM VIAGEM', 'INDISPONIVEL', 'SUSPENSO', 'DESATIVADO'), nome ASC",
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
        *items_map.entry(did).or_insert(0) += count_food_items(ped_json.as_deref());
    }
    let today_map: std::collections::HashMap<i32, i32> = today_routes.into_iter().collect();

    let out = rows
        .into_iter()
        .map(|r| DriverFullDto {
            active_orders_count: *orders_map.get(&r.id).unwrap_or(&0),
            active_items_count: *items_map.get(&r.id).unwrap_or(&0),
            rotas_hoje: *today_map.get(&r.id).unwrap_or(&0),
            id: r.id,
            nome: r.nome,
            cpf: r.cpf,
            celular: r.celular,
            veiculo: r.veiculo,
            placa: r.placa,
            status: r.status,
            capacidade_bag: r.capacidade_bag.max(1),
        })
        .collect();
    Ok(Json(out))
}

async fn create_driver(
    State(state): State<AppState>,
    claims: Claims,
    Json(payload): Json<DriverPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    if payload.nome.trim().is_empty() {
        return Err(AppError::BadRequest("Nome obrigatório".into()));
    }
    let status = payload
        .status
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "DISPONIVEL".into());
    let placa = payload
        .placa
        .unwrap_or_default()
        .trim()
        .to_uppercase();
    let cap = payload.capacidade_bag.unwrap_or(3).clamp(1, 20);

    let res = sqlx::query(
        "INSERT INTO deliv_entregadores (cliente_id, nome, cpf, celular, veiculo, placa, status, capacidade_bag) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(claims.cliente_id)
    .bind(payload.nome.trim())
    .bind(payload.cpf.unwrap_or_default().trim().to_string())
    .bind(payload.celular.unwrap_or_default().trim().to_string())
    .bind(payload.veiculo.unwrap_or_default().trim().to_string())
    .bind(&placa)
    .bind(&status)
    .bind(cap)
    .execute(&state.db)
    .await?;
    Ok(Json(serde_json::json!({ "id": res.last_insert_id() })))
}

async fn update_driver(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(payload): Json<DriverPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let status = payload
        .status
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "DISPONIVEL".into());
    let placa = payload
        .placa
        .unwrap_or_default()
        .trim()
        .to_uppercase();
    let cap = payload.capacidade_bag.unwrap_or(3).clamp(1, 20);

    // Bloqueia sair de EM VIAGEM se ainda houver entregas ativas na rota
    if status != "EM VIAGEM" {
        let active_routes: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM deliv_pedidos WHERE cliente_id = ? AND entregador_id = ? AND status IN (3, 11)",
        )
        .bind(claims.cliente_id)
        .bind(id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);
        if active_routes > 0 {
            return Err(AppError::BadRequest(format!(
                "Não é possível alterar para {status}: entregador possui {active_routes} pedido(s) em rota."
            )));
        }
    }

    sqlx::query(
        "UPDATE deliv_entregadores SET nome = ?, cpf = ?, celular = ?, veiculo = ?, placa = ?, status = ?, capacidade_bag = ? WHERE id = ? AND cliente_id = ?",
    )
    .bind(payload.nome.trim())
    .bind(payload.cpf.unwrap_or_default().trim().to_string())
    .bind(payload.celular.unwrap_or_default().trim().to_string())
    .bind(payload.veiculo.unwrap_or_default().trim().to_string())
    .bind(&placa)
    .bind(&status)
    .bind(cap)
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct DriverStatusPayload {
    status: String,
}

async fn toggle_driver_status(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(payload): Json<DriverStatusPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let next_status = payload.status.trim();
    if next_status != "EM VIAGEM" {
        let active_routes: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM deliv_pedidos WHERE cliente_id = ? AND entregador_id = ? AND status IN (3, 11)",
        )
        .bind(claims.cliente_id)
        .bind(id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);
        if active_routes > 0 {
            return Err(AppError::BadRequest(format!(
                "Entregador em rota com {active_routes} pedido(s) ativo(s). Conclua as entregas antes de alterar para {next_status}."
            )));
        }
    }

    sqlx::query("UPDATE deliv_entregadores SET status = ? WHERE id = ? AND cliente_id = ?")
        .bind(next_status)
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;

    // Se o motoboy foi colocado como DISPONIVEL ou EM VIAGEM, registra automaticamente como TRABALHOU hoje na escala
    if next_status == "DISPONIVEL" || next_status == "EM VIAGEM" {
        let _ = sqlx::query(
            "INSERT IGNORE INTO deliv_entregadores_escala (cliente_id, entregador_id, data_escala, status, diaria_cents, hora_extra_cents, obs) VALUES (?, ?, CURDATE(), 'TRABALHOU', 0, 0, NULL)",
        )
        .bind(claims.cliente_id)
        .bind(id)
        .execute(&state.db)
        .await;
    }

    Ok(Json(serde_json::json!({ "ok": true })))
}

// ---------------- MESAS ----------------
#[derive(FromRow, Serialize)]
struct TableDto {
    id: i32,
    nome: String,
}

#[derive(Deserialize)]
struct TablePayload {
    nome: String,
}

async fn list_tables(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<TableDto>>> {
    let rows = sqlx::query_as::<_, TableDto>(
        "SELECT id, nome FROM deliv_user WHERE cliente_id = ? AND isMesa = 1 ORDER BY nome ASC",
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

async fn create_table(
    State(state): State<AppState>,
    claims: Claims,
    Json(payload): Json<TablePayload>,
) -> ApiResult<Json<serde_json::Value>> {
    if payload.nome.trim().is_empty() {
        return Err(AppError::BadRequest("Nome/número da mesa obrigatório".into()));
    }
    let res = sqlx::query(
        "INSERT INTO deliv_user (cliente_id, nome, celular, isMesa) VALUES (?, ?, '', 1)",
    )
    .bind(claims.cliente_id)
    .bind(payload.nome.trim())
    .execute(&state.db)
    .await?;
    Ok(Json(serde_json::json!({ "id": res.last_insert_id() })))
}

async fn delete_table(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query("DELETE FROM deliv_user WHERE id = ? AND cliente_id = ? AND isMesa = 1")
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub fn extract_table_num_str(raw: &str) -> String {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() {
        digits
    } else {
        raw.trim().to_string()
    }
}

pub fn calc_items_subtotal_cents(items: &[Value]) -> i32 {
    items
        .iter()
        .map(|it| {
            let qtd = it.get("prd_qtd").and_then(|v| v.as_i64()).unwrap_or(1).max(0) as i32;
            let val = it.get("prd_valor").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let addons_sum: i32 = it
                .get("adicionais")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .map(|a| {
                            let aq = a.get("adc_qtd").and_then(|v| v.as_i64()).unwrap_or(1).max(1) as i32;
                            let av = a.get("adc_valor").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                            aq * av
                        })
                        .sum()
                })
                .unwrap_or(0);
            (val + addons_sum) * qtd
        })
        .sum()
}

pub fn order_matches_table(
    dados_entrega: Option<&str>,
    nome_retirada: Option<&str>,
    tipo_entrega: &str,
    target_num: &str,
) -> bool {
    if let Some(raw) = dados_entrega {
        if let Ok(v) = serde_json::from_str::<Value>(raw) {
            if let Some(m) = v.get("mesa").and_then(|x| x.as_str()) {
                if !m.trim().is_empty() && extract_table_num_str(m) == target_num {
                    return true;
                }
            }
        }
    }
    if tipo_entrega == "mesa" {
        if let Some(nr) = nome_retirada {
            if extract_table_num_str(nr) == target_num {
                return true;
            }
        }
    }
    false
}

#[derive(FromRow)]
struct OpenTableOrderRow {
    pedido_num: i32,
    pedido_sequencial: i32,
    pedido: Option<String>,
    dados_entrega: Option<String>,
    nome_retirada: Option<String>,
    tipo_entrega: String,
    desconto: i32,
    rastreio: Option<String>,
}

async fn find_open_orders_for_table(
    db: &sqlx::MySqlPool,
    cliente_id: i32,
    table_num: &str,
) -> ApiResult<Vec<OpenTableOrderRow>> {
    let rows = sqlx::query_as::<_, OpenTableOrderRow>(
        r#"
        SELECT pedido_num, pedido_sequencial, pedido, dados_entrega, nome_retirada,
               tipo_entrega, CAST(COALESCE(desconto, 0) AS SIGNED) AS desconto, rastreio
        FROM deliv_pedidos
        WHERE cliente_id = ? AND status NOT IN (4, 5, 6)
          AND (tipo_entrega = 'mesa' OR dados_entrega LIKE '%"mesa"%')
        ORDER BY pedido_num ASC
        "#,
    )
    .bind(cliente_id)
    .fetch_all(db)
    .await?;

    Ok(rows
        .into_iter()
        .filter(|r| {
            order_matches_table(
                r.dados_entrega.as_deref(),
                r.nome_retirada.as_deref(),
                &r.tipo_entrega,
                table_num,
            )
        })
        .collect())
}

#[derive(Deserialize)]
struct TableAddItemInput {
    #[serde(default)]
    prd_id: i32,
    combo_id: Option<i32>,
    qtd: i32,
    obs: Option<String>,
    addon_ids: Option<Vec<i32>>,
}

#[derive(Deserialize)]
struct TableAddItemsPayload {
    items: Vec<TableAddItemInput>,
    customer_name: Option<String>,
    attendant_name: Option<String>,
    security_pin: Option<String>,
}

async fn add_table_items(
    State(state): State<AppState>,
    claims: Claims,
    Path(table_id): Path<i32>,
    Json(payload): Json<TableAddItemsPayload>,
) -> ApiResult<Json<Value>> {
    if payload.items.is_empty() {
        return Err(AppError::BadRequest("Selecione pelo menos um item".into()));
    }

    let table_nome: String = sqlx::query_scalar(
        "SELECT nome FROM deliv_user WHERE id = ? AND cliente_id = ? AND isMesa = 1 LIMIT 1",
    )
    .bind(table_id)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Mesa não encontrada".into()))?;

    let items_summary = format!("{} item(ns) lançados pelo sistema", payload.items.len());
    verify_action_pin(
        &state.db,
        claims.cliente_id,
        claims.sub,
        "add_table_item",
        payload.security_pin.as_deref(),
        &table_nome,
        &items_summary,
    )
    .await?;

    let table_num = extract_table_num_str(&table_nome);
    let now_hhmm = Local::now().format("%H:%M").to_string();
    let attendant_clean = payload
        .attendant_name
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();

    // Build new items list from DB prices (honoring promo prices, addons & combos)
    crate::routes::menu::ensure_product_promo_table(&state.db).await;
    let mut new_items: Vec<Value> = Vec::new();
    for item in &payload.items {
        if item.qtd <= 0 {
            continue;
        }
        if let Some(cid) = item.combo_id {
            crate::routes::menu::ensure_combos_tables(&state.db).await;
            let all_combos =
                crate::routes::menu::load_combos_for_client(&state.db, claims.cliente_id, true)
                    .await;
            let combo = all_combos
                .into_iter()
                .find(|c| c.id == cid)
                .ok_or_else(|| AppError::BadRequest(format!("Combo {} não encontrado", cid)))?;
            let summary = combo
                .items
                .iter()
                .map(|ci| format!("{}x {}", ci.qtd, ci.prd_descr))
                .collect::<Vec<_>>()
                .join(" + ");
            let user_obs = item.obs.as_deref().unwrap_or("").trim();
            let desc_clean = combo.descricao.trim();
            let effective_summary = if !summary.is_empty() {
                summary.clone()
            } else {
                desc_clean.to_string()
            };
            let final_obs = match (effective_summary.is_empty(), user_obs.is_empty()) {
                (true, true) => String::new(),
                (true, false) => user_obs.to_string(),
                (false, true) => format!("Itens: {}", effective_summary),
                (false, false) => format!("Itens: {} | Obs: {}", effective_summary, user_obs),
            };
            let mut obj = json!({
                "prd_id": -cid,
                "prd_cod": 0,
                "prd_descr": format!("Combo: {}", combo.nome),
                "prd_qtd": item.qtd,
                "prd_valor": combo.preco_cents,
                "prd_obs": final_obs,
                "grupos": [],
                "adicionais": [],
                "adicionado_em": now_hhmm,
            });
            if !attendant_clean.is_empty() {
                obj["garcom"] = json!(attendant_clean);
            }
            new_items.push(obj);
            continue;
        }

        let (prd_id, prd_codigo, prd_descr, base_preco, promo_preco): (i32, i32, String, i32, i32) =
            sqlx::query_as(
                "SELECT p.prd_id, CAST(p.prd_codigo AS SIGNED), p.prd_descr, CAST(p.prd_preco AS SIGNED), CAST(COALESCE(pr.preco_promo_cents, 0) AS SIGNED) FROM deliv_produtos AS p LEFT JOIN deliv_produtos_promo AS pr ON pr.prd_id = p.prd_id AND pr.cliente_id = p.cliente_id WHERE p.prd_id = ? AND p.cliente_id = ? LIMIT 1",
            )
            .bind(item.prd_id)
            .bind(claims.cliente_id)
            .fetch_optional(&state.db)
            .await?
            .ok_or_else(|| AppError::BadRequest(format!("Produto {} não encontrado", item.prd_id)))?;

        let prd_preco = if promo_preco > 0 && promo_preco < base_preco {
            promo_preco
        } else {
            base_preco
        };

        let mut addons_json: Vec<Value> = Vec::new();
        if let Some(aids) = &item.addon_ids {
            for &aid in aids {
                if let Some((adc_id, adc_descr, adc_valor)) = sqlx::query_as::<_, (i32, String, i32)>(
                    "SELECT adc_id, adc_descr, CAST(adc_valor AS SIGNED) FROM deliv_adicionais WHERE adc_id = ? AND cliente_id = ? LIMIT 1",
                )
                .bind(aid)
                .bind(claims.cliente_id)
                .fetch_optional(&state.db)
                .await?
                {
                    addons_json.push(json!({
                        "adc_id": adc_id,
                        "adc_descr": adc_descr,
                        "adc_qtd": 1,
                        "adc_valor": adc_valor,
                    }));
                }
            }
        }

        let mut obj = json!({
            "prd_id": prd_id,
            "prd_cod": prd_codigo,
            "prd_descr": prd_descr,
            "prd_qtd": item.qtd,
            "prd_valor": prd_preco,
            "prd_obs": item.obs.clone().unwrap_or_default(),
            "grupos": [],
            "adicionais": addons_json,
            "adicionado_em": now_hhmm,
        });
        if !attendant_clean.is_empty() {
            obj["garcom"] = json!(attendant_clean);
        }
        new_items.push(obj);
    }

    if new_items.is_empty() {
        return Err(AppError::BadRequest("Nenhum item válido".into()));
    }

    let open_orders = find_open_orders_for_table(&state.db, claims.cliente_id, &table_num).await?;

    if let Some(primary) = open_orders.first() {
        // Append as a new round to the primary open comanda!
        let mut merged_items: Vec<Value> = primary
            .pedido
            .as_deref()
            .and_then(|s| serde_json::from_str::<Vec<Value>>(s).ok())
            .unwrap_or_default();

        let max_rodada = merged_items
            .iter()
            .filter_map(|it| it.get("rodada").and_then(|r| r.as_i64()))
            .max()
            .unwrap_or(1) as i32;
        let next_rodada = max_rodada + 1;

        for it in &mut new_items {
            if let Some(obj) = it.as_object_mut() {
                obj.insert("rodada".into(), json!(next_rodada));
            }
        }
        merged_items.extend(new_items);

        let new_subtotal = calc_items_subtotal_cents(&merged_items);
        let new_total = (new_subtotal - primary.desconto).max(0);
        let pedido_json = serde_json::to_string(&merged_items)
            .map_err(|e| AppError::Internal(format!("Erro ao serializar itens: {e}")))?;

        let mut dados_val: Value = primary
            .dados_entrega
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_else(|| json!({ "origem": "mesa", "mesa": table_num }));
        if let Some(obj) = dados_val.as_object_mut() {
            obj.insert("rodadas".into(), json!(next_rodada));
            obj.insert("mesa".into(), json!(table_num));
            obj.insert("ultima_rodada_em".into(), json!(now_hhmm));
        }

        sqlx::query(
            "UPDATE deliv_pedidos SET pedido = ?, total = ?, dados_entrega = ? WHERE pedido_num = ? AND cliente_id = ?",
        )
        .bind(&pedido_json)
        .bind(new_total)
        .bind(dados_val.to_string())
        .bind(primary.pedido_num)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;

        return Ok(Json(json!({
            "ok": true,
            "pedido_num": primary.pedido_num,
            "rodada": next_rodada,
            "total_cents": new_total
        })));
    }

    // No open comanda yet -> open a fresh comanda for this table
    for it in &mut new_items {
        if let Some(obj) = it.as_object_mut() {
            obj.insert("rodada".into(), json!(1));
        }
    }
    let total_cents = calc_items_subtotal_cents(&new_items);
    let pedido_json = serde_json::to_string(&new_items)
        .map_err(|e| AppError::Internal(format!("Erro ao serializar itens: {e}")))?;

    let mut tx = state.db.begin().await?;

    let today_orders_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM deliv_pedidos WHERE cliente_id = ? AND DATE(data_pedido) = CURDATE()",
    )
    .bind(claims.cliente_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap_or(0);

    let seq_row: Option<i32> = sqlx::query_scalar(
        "SELECT seq_atual FROM deliv_sequencial_pedidos WHERE seq_cliente_id = ? FOR UPDATE",
    )
    .bind(claims.cliente_id)
    .fetch_optional(&mut *tx)
    .await?;

    let pedido_sequencial = if today_orders_count == 0 {
        if seq_row.is_some() {
            sqlx::query("UPDATE deliv_sequencial_pedidos SET seq_atual = 2 WHERE seq_cliente_id = ?")
                .bind(claims.cliente_id)
                .execute(&mut *tx)
                .await?;
        } else {
            sqlx::query("INSERT INTO deliv_sequencial_pedidos (seq_cliente_id, seq_atual) VALUES (?, 2)")
                .bind(claims.cliente_id)
                .execute(&mut *tx)
                .await?;
        }
        1
    } else if let Some(seq) = seq_row {
        sqlx::query("UPDATE deliv_sequencial_pedidos SET seq_atual = ? WHERE seq_cliente_id = ?")
            .bind(seq + 1)
            .bind(claims.cliente_id)
            .execute(&mut *tx)
            .await?;
        seq
    } else {
        sqlx::query("INSERT INTO deliv_sequencial_pedidos (seq_cliente_id, seq_atual) VALUES (?, 2)")
            .bind(claims.cliente_id)
            .execute(&mut *tx)
            .await?;
        1
    };

    let cname = payload
        .customer_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let nome_retirada = match cname {
        Some(n) => format!("{} • {}", table_nome, n),
        None => table_nome.clone(),
    };

    let dados_json = json!({
        "origem": "mesa",
        "mesa": table_num,
        "rodadas": 1,
        "atendente": attendant_clean,
        "ultima_rodada_em": now_hhmm,
    })
    .to_string();

    let insert_res = sqlx::query(
        r#"
        INSERT INTO deliv_pedidos
            (pedido_sequencial, cliente_id, user_id, total, desconto, frete, cupom,
             meio_pagamento, tipo_entrega, dados_entrega, troco, pedido, status,
             nome_retirada, impresso)
        VALUES (?, ?, ?, ?, 0, 0, '', 'mesa', 'mesa', ?, '', ?, 1, ?, 0)
        "#,
    )
    .bind(pedido_sequencial)
    .bind(claims.cliente_id)
    .bind(table_id)
    .bind(total_cents)
    .bind(&dados_json)
    .bind(&pedido_json)
    .bind(&nome_retirada)
    .execute(&mut *tx)
    .await?;

    let pedido_num = insert_res.last_insert_id() as i32;
    let rastreio = md5_hex(&pedido_num.to_string());
    sqlx::query("UPDATE deliv_pedidos SET rastreio = ? WHERE pedido_num = ?")
        .bind(&rastreio)
        .bind(pedido_num)
        .execute(&mut *tx)
        .await?;
    let _ = sqlx::query("INSERT INTO deliv_pedidos_eventos (pedido_num, status) VALUES (?, 1)")
        .bind(pedido_num)
        .execute(&mut *tx)
        .await;

    tx.commit().await?;

    Ok(Json(json!({
        "ok": true,
        "pedido_num": pedido_num,
        "pedido_sequencial": pedido_sequencial,
        "rodada": 1,
        "total_cents": total_cents
    })))
}

#[derive(Deserialize)]
struct UpdateTableItemsPayload {
    pedido_num: i32,
    items: Vec<Value>,
    security_pin: Option<String>,
    audit_reason: Option<String>,
}

async fn update_table_items(
    State(state): State<AppState>,
    claims: Claims,
    Path(table_id): Path<i32>,
    Json(payload): Json<UpdateTableItemsPayload>,
) -> ApiResult<Json<Value>> {
    let table_nome: String = sqlx::query_scalar(
        "SELECT nome FROM deliv_user WHERE id = ? AND cliente_id = ? AND isMesa = 1 LIMIT 1",
    )
    .bind(table_id)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .unwrap_or_else(|| format!("Mesa #{table_id}"));

    let reason = payload
        .audit_reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Alteração/exclusão de item na comanda");

    verify_action_pin(
        &state.db,
        claims.cliente_id,
        claims.sub,
        "edit_table_item",
        payload.security_pin.as_deref(),
        &table_nome,
        reason,
    )
    .await?;

    let cleaned: Vec<Value> = payload
        .items
        .into_iter()
        .filter(|it| it.get("prd_qtd").and_then(|v| v.as_i64()).unwrap_or(0) > 0)
        .collect();

    if cleaned.is_empty() {
        // All items removed -> cancel/free this comanda order
        sqlx::query(
            "UPDATE deliv_pedidos SET pedido = '[]', total = 0, status = 5 WHERE pedido_num = ? AND cliente_id = ?",
        )
        .bind(payload.pedido_num)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
        return Ok(Json(json!({ "ok": true, "closed": true, "total_cents": 0 })));
    }

    let desconto: i32 = sqlx::query_scalar(
        "SELECT CAST(COALESCE(desconto, 0) AS SIGNED) FROM deliv_pedidos WHERE pedido_num = ? AND cliente_id = ? LIMIT 1",
    )
    .bind(payload.pedido_num)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .unwrap_or(0);

    let new_subtotal = calc_items_subtotal_cents(&cleaned);
    let new_total = (new_subtotal - desconto).max(0);
    let pedido_json = serde_json::to_string(&cleaned)
        .map_err(|e| AppError::Internal(format!("Erro ao serializar itens: {e}")))?;

    sqlx::query(
        "UPDATE deliv_pedidos SET pedido = ?, total = ? WHERE pedido_num = ? AND cliente_id = ?",
    )
    .bind(&pedido_json)
    .bind(new_total)
    .bind(payload.pedido_num)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    Ok(Json(json!({
        "ok": true,
        "closed": false,
        "total_cents": new_total
    })))
}

#[derive(Deserialize)]
struct CloseTablePayload {
    meio_pagamento: String,
    #[serde(default)]
    taxa_servico_pct: i32,
    #[serde(default)]
    couvert_cents: i32,
    #[serde(default)]
    couvert_pessoas: i32,
    #[serde(default)]
    desconto_cents: i32,
    security_pin: Option<String>,
}

async fn close_table_comanda(
    State(state): State<AppState>,
    claims: Claims,
    Path(table_id): Path<i32>,
    Json(payload): Json<CloseTablePayload>,
) -> ApiResult<Json<Value>> {
    let table_nome: String = sqlx::query_scalar(
        "SELECT nome FROM deliv_user WHERE id = ? AND cliente_id = ? AND isMesa = 1 LIMIT 1",
    )
    .bind(table_id)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Mesa não encontrada".into()))?;

    let close_detail = format!(
        "Fechamento ({}, garçom {}%, couvert R$ {:.2})",
        payload.meio_pagamento.trim().to_uppercase(),
        payload.taxa_servico_pct,
        (payload.couvert_cents.max(0) as f64) / 100.0
    );
    verify_action_pin(
        &state.db,
        claims.cliente_id,
        claims.sub,
        "close_table",
        payload.security_pin.as_deref(),
        &table_nome,
        &close_detail,
    )
    .await?;

    let table_num = extract_table_num_str(&table_nome);
    let open_orders = find_open_orders_for_table(&state.db, claims.cliente_id, &table_num).await?;
    if open_orders.is_empty() {
        return Err(AppError::BadRequest("Esta mesa não possui comanda aberta".into()));
    }

    let pay_method = payload.meio_pagamento.trim();
    let pay_method = if pay_method.is_empty() { "dinheiro" } else { pay_method };
    let svc_pct = payload.taxa_servico_pct.clamp(0, 30);
    let couvert_total = payload.couvert_cents.max(0);
    let couvert_pessoas = payload.couvert_pessoas.max(0);
    let extra_desc = payload.desconto_cents.max(0);

    let mut grand_total = 0i32;
    for (idx, ord) in open_orders.iter().enumerate() {
        let items: Vec<Value> = ord
            .pedido
            .as_deref()
            .and_then(|s| serde_json::from_str::<Vec<Value>>(s).ok())
            .unwrap_or_default();
        let sub = calc_items_subtotal_cents(&items);
        let svc_cents = if svc_pct > 0 {
            ((sub as f64) * (svc_pct as f64) / 100.0).round() as i32
        } else {
            0
        };
        let couvert_applied = if idx == 0 { couvert_total } else { 0 };
        let desc_applied = if idx == 0 {
            ord.desconto + extra_desc
        } else {
            ord.desconto
        };
        let final_total = (sub + svc_cents + couvert_applied - desc_applied).max(0);
        grand_total += final_total;

        let mut dados_val: Value = ord
            .dados_entrega
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_else(|| json!({ "origem": "mesa", "mesa": table_num }));
        if let Some(obj) = dados_val.as_object_mut() {
            obj.insert("pagamento_registrado".into(), json!(true));
            obj.insert("taxa_servico_pct".into(), json!(svc_pct));
            obj.insert("taxa_servico_cents".into(), json!(svc_cents));
            obj.insert("couvert_cents".into(), json!(couvert_applied));
            obj.insert("couvert_pessoas".into(), json!(couvert_pessoas));
        }

        sqlx::query(
            "UPDATE deliv_pedidos SET meio_pagamento = ?, desconto = ?, total = ?, dados_entrega = ?, status = 6 WHERE pedido_num = ? AND cliente_id = ?",
        )
        .bind(pay_method)
        .bind(desc_applied)
        .bind(final_total)
        .bind(dados_val.to_string())
        .bind(ord.pedido_num)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;

        let _ = sqlx::query("INSERT INTO deliv_pedidos_eventos (pedido_num, status) VALUES (?, 6)")
            .bind(ord.pedido_num)
            .execute(&state.db)
            .await;
    }

    Ok(Json(json!({
        "ok": true,
        "closed_orders": open_orders.len(),
        "total_cents": grand_total
    })))
}

#[derive(Deserialize)]
struct TransferTablePayload {
    target_table_id: i32,
}

async fn transfer_table_comanda(
    State(state): State<AppState>,
    claims: Claims,
    Path(table_id): Path<i32>,
    Json(payload): Json<TransferTablePayload>,
) -> ApiResult<Json<Value>> {
    if table_id == payload.target_table_id {
        return Err(AppError::BadRequest("Selecione uma mesa diferente".into()));
    }

    let source_nome: String = sqlx::query_scalar(
        "SELECT nome FROM deliv_user WHERE id = ? AND cliente_id = ? AND isMesa = 1 LIMIT 1",
    )
    .bind(table_id)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Mesa de origem não encontrada".into()))?;

    let target_nome: String = sqlx::query_scalar(
        "SELECT nome FROM deliv_user WHERE id = ? AND cliente_id = ? AND isMesa = 1 LIMIT 1",
    )
    .bind(payload.target_table_id)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Mesa de destino não encontrada".into()))?;

    let src_num = extract_table_num_str(&source_nome);
    let dst_num = extract_table_num_str(&target_nome);
    let open_orders = find_open_orders_for_table(&state.db, claims.cliente_id, &src_num).await?;
    if open_orders.is_empty() {
        return Err(AppError::BadRequest("Mesa de origem não possui comanda aberta".into()));
    }

    for ord in &open_orders {
        let mut dados_val: Value = ord
            .dados_entrega
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_else(|| json!({ "origem": "mesa" }));
        if let Some(obj) = dados_val.as_object_mut() {
            obj.insert("mesa".into(), json!(dst_num));
        }

        let next_nome_retirada = match ord.nome_retirada.as_deref() {
            Some(nr) if nr.contains('•') => {
                let suffix = nr.split('•').skip(1).collect::<Vec<_>>().join("•");
                format!("{} • {}", target_nome, suffix.trim())
            }
            _ => target_nome.clone(),
        };

        sqlx::query(
            "UPDATE deliv_pedidos SET dados_entrega = ?, nome_retirada = ? WHERE pedido_num = ? AND cliente_id = ?",
        )
        .bind(dados_val.to_string())
        .bind(&next_nome_retirada)
        .bind(ord.pedido_num)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    }

    Ok(Json(json!({ "ok": true, "transferred": open_orders.len() })))
}

// ---------------- MINHA EMPRESA ----------------
async fn ensure_company_segment_column(db: &sqlx::MySqlPool) {
    let _ = sqlx::query(
        "ALTER TABLE deliv_cliente ADD COLUMN IF NOT EXISTS segmento VARCHAR(160) NOT NULL DEFAULT 'misto'",
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        "ALTER TABLE deliv_cliente MODIFY COLUMN segmento VARCHAR(160) NOT NULL DEFAULT 'misto'",
    )
    .execute(db)
    .await;
}

fn normalize_company_segment(raw: Option<&str>) -> String {
    let input = raw.unwrap_or("misto").trim().to_lowercase();
    if input.is_empty() || input == "misto" {
        return "misto".to_string();
    }
    let mut out: Vec<&str> = Vec::new();
    for part in input.split(',') {
        let valid = match part.trim() {
            "hamburgueria" => Some("hamburgueria"),
            "pizzaria" => Some("pizzaria"),
            "sushi" => Some("sushi"),
            "acaiteria" => Some("acaiteria"),
            "sorveteria" => Some("sorveteria"),
            "restaurante" => Some("restaurante"),
            _ => None,
        };
        if let Some(s) = valid {
            if !out.contains(&s) {
                out.push(s);
            }
        }
    }
    if out.is_empty() {
        "misto".to_string()
    } else {
        out.join(",")
    }
}

async fn ensure_segment_builder_categories(db: &sqlx::MySqlPool, cliente_id: i32, segmento: &str) {
    let segs: Vec<&str> = segmento.split(',').map(|s| s.trim()).collect();
    let is_misto = segs.len() == 1 && segs[0] == "misto";
    let targets: [(&str, &str, &str, &str, i32); 2] = [
        ("acaiteria", "Monte seu Açaí", "🍧", "%monte%a%a%", 999),
        ("sorveteria", "Monte seu Sorvete", "🍨", "%monte%sorvet%", 998),
    ];
    for (seg_key, cat_name, emoji, like_pattern, prio) in targets {
        if segs.contains(&seg_key) {
            let existing_id: Option<i32> = sqlx::query_scalar(
                "SELECT cat_id FROM deliv_categorias WHERE cliente_id = ? AND LOWER(cat_descr) LIKE ? LIMIT 1",
            )
            .bind(cliente_id)
            .bind(like_pattern)
            .fetch_optional(db)
            .await
            .unwrap_or(None);

            if let Some(cid) = existing_id {
                let _ = sqlx::query(
                    "UPDATE deliv_categorias SET cat_disponivel = 1 WHERE cliente_id = ? AND cat_id = ?",
                )
                .bind(cliente_id)
                .bind(cid)
                .execute(db)
                .await;
            } else if let Ok(res) = sqlx::query(
                "INSERT INTO deliv_categorias (cliente_id, cat_descr, cat_disponivel, cat_prioridade, show_img) VALUES (?, ?, 1, ?, 1)",
            )
            .bind(cliente_id)
            .bind(cat_name)
            .bind(prio)
            .execute(db)
            .await
            {
                let new_cat_id = res.last_insert_id() as i32;
                let _ = sqlx::query(
                    "INSERT INTO deliv_categoria_config (cat_id, cliente_id, display_mode, is_combo_cat, cat_emoji) VALUES (?, ?, 'default', 1, ?) ON DUPLICATE KEY UPDATE is_combo_cat = 1, cat_emoji = VALUES(cat_emoji)",
                )
                .bind(new_cat_id)
                .bind(cliente_id)
                .bind(emoji)
                .execute(db)
                .await;
            }
        } else if !is_misto {
            // Se o restaurante desmarcou Açaiteria/Sorveteria, pausa a categoria no cardápio público sem apagar os dados
            let _ = sqlx::query(
                "UPDATE deliv_categorias SET cat_disponivel = 0 WHERE cliente_id = ? AND LOWER(cat_descr) LIKE ?",
            )
            .bind(cliente_id)
            .bind(like_pattern)
            .execute(db)
            .await;
        }
    }
}

#[derive(FromRow, Serialize, Deserialize)]
struct CompanyDto {
    id: i32,
    nome: String,
    sigla: String,
    email: Option<String>,
    doc: Option<String>,
    contato_1: Option<String>,
    whatsapp: Option<String>,
    cep: Option<String>,
    endereco: Option<String>,
    numero: Option<String>,
    bairro: Option<String>,
    cidade: Option<String>,
    estado: Option<String>,
    desc_landpage: Option<String>,
    lat: Option<String>,
    lng: Option<String>,
    logo: Option<String>,
    bkg: Option<String>,
    username: Option<String>,
    segmento: Option<String>,
}

#[derive(Deserialize)]
struct UpdateCompanyPayload {
    nome: String,
    email: Option<String>,
    doc: Option<String>,
    contato_1: Option<String>,
    whatsapp: Option<String>,
    cep: Option<String>,
    endereco: Option<String>,
    numero: Option<String>,
    bairro: Option<String>,
    cidade: Option<String>,
    estado: Option<String>,
    desc_landpage: Option<String>,
    novo_username: Option<String>,
    nova_senha: Option<String>,
    segmento: Option<String>,
}

async fn get_company(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<CompanyDto>> {
    ensure_company_segment_column(&state.db).await;
    let row = sqlx::query_as::<_, CompanyDto>(
        r#"
        SELECT dc.id, dc.nome, dc.sigla, dc.email, dc.doc, dc.contato_1, dc.whatsapp,
               dc.cep, dc.endereco, dc.numero, dc.bairro, dc.cidade, dc.estado,
               dc.desc_landpage, dc.lat, dc.lng, dc.logo, dc.bkg,
               (SELECT username FROM deliv_user_cliente WHERE id = ? LIMIT 1) AS username,
               COALESCE(NULLIF(dc.segmento, ''), 'misto') AS segmento
        FROM deliv_cliente AS dc
        WHERE dc.id = ?
        LIMIT 1
        "#,
    )
    .bind(claims.sub)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Empresa não encontrada".into()))?;
    if let Some(ref seg) = row.segmento {
        ensure_segment_builder_categories(&state.db, claims.cliente_id, seg).await;
    }
    Ok(Json(row))
}

async fn update_company(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<UpdateCompanyPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    ensure_company_segment_column(&state.db).await;
    let segmento = normalize_company_segment(p.segmento.as_deref());
    sqlx::query(
        r#"
        UPDATE deliv_cliente
        SET nome = ?, email = ?, doc = ?, contato_1 = ?, whatsapp = ?,
            cep = ?, endereco = ?, numero = ?, bairro = ?, cidade = ?, estado = ?, desc_landpage = ?,
            segmento = ?
        WHERE id = ?
        "#,
    )
    .bind(p.nome.trim())
    .bind(p.email.unwrap_or_default())
    .bind(p.doc.unwrap_or_default())
    .bind(p.contato_1.unwrap_or_default())
    .bind(p.whatsapp.unwrap_or_default())
    .bind(p.cep.unwrap_or_default())
    .bind(p.endereco.unwrap_or_default())
    .bind(p.numero.unwrap_or_default())
    .bind(p.bairro.unwrap_or_default())
    .bind(p.cidade.unwrap_or_default())
    .bind(p.estado.unwrap_or_default())
    .bind(p.desc_landpage.unwrap_or_default())
    .bind(&segmento)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    ensure_segment_builder_categories(&state.db, claims.cliente_id, &segmento).await;

    let mut updated_username: Option<String> = None;
    if let Some(new_user) = p.novo_username {
        let trimmed = new_user.trim();
        if !trimmed.is_empty() {
            if trimmed.len() < 3 {
                return Err(AppError::BadRequest(
                    "O nome de usuário deve ter pelo menos 3 caracteres.".into(),
                ));
            }
            if trimmed.contains(' ') {
                return Err(AppError::BadRequest(
                    "O nome de usuário não pode conter espaços.".into(),
                ));
            }
            let conflict: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM deliv_user_cliente WHERE LOWER(username) = LOWER(?) AND id != ?",
            )
            .bind(trimmed)
            .bind(claims.sub)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);

            if conflict > 0 {
                return Err(AppError::BadRequest(
                    "Este nome de usuário já está em uso por outra conta.".into(),
                ));
            }

            sqlx::query("UPDATE deliv_user_cliente SET username = ? WHERE id = ?")
                .bind(trimmed)
                .bind(claims.sub)
                .execute(&state.db)
                .await?;
            updated_username = Some(trimmed.to_string());
        }
    }

    if let Some(new_pw) = p.nova_senha {
        let trimmed = new_pw.trim();
        if !trimmed.is_empty() {
            sqlx::query("UPDATE deliv_user_cliente SET password = ? WHERE id = ?")
                .bind(md5_hex(trimmed))
                .bind(claims.sub)
                .execute(&state.db)
                .await?;
        }
    }

    Ok(Json(serde_json::json!({
        "ok": true,
        "username": updated_username
    })))
}

#[derive(Deserialize)]
struct CompanyCoordsPayload {
    lat: String,
    lng: String,
}

async fn update_company_coords(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<CompanyCoordsPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query("UPDATE deliv_cliente SET lat = ?, lng = ? WHERE id = ?")
        .bind(p.lat.trim())
        .bind(p.lng.trim())
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

fn decode_base64(input: &str) -> Result<Vec<u8>, AppError> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' => continue,
            _ => return Err(AppError::BadRequest("Imagem inválida".into())),
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

#[derive(Deserialize)]
struct CompanyMediaPayload {
    kind: String, // "logo" | "bkg"
    data_url: String,
}

async fn upload_company_media(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<CompanyMediaPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    if p.kind != "logo" && p.kind != "bkg" {
        return Err(AppError::BadRequest("Tipo de mídia inválido".into()));
    }
    let (header, b64) = p
        .data_url
        .split_once(',')
        .ok_or_else(|| AppError::BadRequest("Formato de imagem inválido".into()))?;
    let ext = if header.contains("png") {
        "png"
    } else if header.contains("webp") {
        "webp"
    } else {
        "jpg"
    };
    let bytes = decode_base64(b64)?;
    if bytes.len() > 5 * 1024 * 1024 {
        return Err(AppError::BadRequest("Imagem maior que 5MB".into()));
    }

    std::fs::create_dir_all("uploads")
        .map_err(|e| AppError::Internal(format!("Erro ao criar pasta uploads: {e}")))?;

    let ts = chrono::Utc::now().timestamp();
    let filename = format!("company_{}_{}_{}.{}", claims.cliente_id, p.kind, ts, ext);
    let filepath = format!("uploads/{}", filename);
    std::fs::write(&filepath, &bytes)
        .map_err(|e| AppError::Internal(format!("Erro ao salvar imagem: {e}")))?;

    let public_url = format!("/uploads/{}", filename);
    if p.kind == "logo" {
        sqlx::query("UPDATE deliv_cliente SET logo = ? WHERE id = ?")
            .bind(&public_url)
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await?;
    } else {
        sqlx::query("UPDATE deliv_cliente SET bkg = ? WHERE id = ?")
            .bind(&public_url)
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await?;
    }

    Ok(Json(serde_json::json!({ "ok": true, "url": public_url })))
}

#[derive(Serialize, Deserialize, Clone)]
pub struct StorefrontTheme {
    #[serde(default = "default_primary_color")]
    pub primary_color: String,
    #[serde(default = "default_surface_mode")]
    pub surface_mode: String, // "light" | "dark"
    #[serde(default = "default_card_layout")]
    pub card_layout: String, // "list" | "grid"
    #[serde(default = "default_category_style")]
    pub category_style: String, // "circles" | "tabs"
    #[serde(default)]
    pub category_all_img: String,
    #[serde(default)]
    pub category_combos_img: String,
    #[serde(default)]
    pub category_all_label: String,
    #[serde(default)]
    pub category_combos_label: String,
    #[serde(default = "default_button_radius")]
    pub button_radius: String, // "rounded" | "sharp" | "pill"
    #[serde(default)]
    pub banner_enabled: bool,
    #[serde(default)]
    pub banner_text: String,
    #[serde(default = "default_true")]
    pub show_search: bool,
    #[serde(default = "default_true")]
    pub show_address: bool,
    #[serde(default = "default_true")]
    pub show_whatsapp_btn: bool,
    #[serde(default = "default_true")]
    pub show_coupons: bool,
    #[serde(default = "default_true")]
    pub show_featured: bool,
    #[serde(default = "default_featured_title")]
    pub featured_title: String,
    #[serde(default = "default_featured_mode")]
    pub featured_mode: String, // "auto" | "manual"
    #[serde(default)]
    pub featured_product_ids: Vec<i32>,
    // Personalização da Tela de Status / Acompanhamento do Pedido
    #[serde(default = "default_true")]
    pub status_use_brand_color: bool,
    #[serde(default)]
    pub status_accent_color: String,
    #[serde(default)]
    pub status_secondary_color: String,
    #[serde(default = "default_surface_mode")]
    pub status_surface_mode: String, // "light" | "dark"
    #[serde(default = "default_status_header_style")]
    pub status_header_style: String, // "gradient" | "solid" | "minimal"
    #[serde(default = "default_true")]
    pub status_show_logo: bool,
    #[serde(default = "default_status_greeting")]
    pub status_greeting: String,
    #[serde(default)]
    pub status_msg_pending: String,
    #[serde(default)]
    pub status_msg_preparing: String,
    #[serde(default)]
    pub status_msg_delivery: String,
    #[serde(default)]
    pub status_msg_finished: String,
}

fn default_primary_color() -> String {
    "#bd1826".to_string()
}
fn default_surface_mode() -> String {
    "light".to_string()
}
fn default_card_layout() -> String {
    "list".to_string()
}
fn default_category_style() -> String {
    "circles".to_string()
}
fn default_button_radius() -> String {
    "rounded".to_string()
}
fn default_true() -> bool {
    true
}
fn default_featured_title() -> String {
    "Destaques da Casa".to_string()
}
fn default_featured_mode() -> String {
    "auto".to_string()
}
fn default_status_header_style() -> String {
    "gradient".to_string()
}
fn default_status_greeting() -> String {
    "Olá, {nome}!".to_string()
}

impl Default for StorefrontTheme {
    fn default() -> Self {
        Self {
            primary_color: default_primary_color(),
            surface_mode: default_surface_mode(),
            card_layout: default_card_layout(),
            category_style: default_category_style(),
            category_all_img: String::new(),
            category_combos_img: String::new(),
            category_all_label: String::new(),
            category_combos_label: String::new(),
            button_radius: default_button_radius(),
            banner_enabled: false,
            banner_text: String::new(),
            show_search: true,
            show_address: true,
            show_whatsapp_btn: true,
            show_coupons: true,
            show_featured: true,
            featured_title: default_featured_title(),
            featured_mode: default_featured_mode(),
            featured_product_ids: Vec::new(),
            status_use_brand_color: true,
            status_accent_color: String::new(),
            status_secondary_color: String::new(),
            status_surface_mode: default_surface_mode(),
            status_header_style: default_status_header_style(),
            status_show_logo: true,
            status_greeting: default_status_greeting(),
            status_msg_pending: String::new(),
            status_msg_preparing: String::new(),
            status_msg_delivery: String::new(),
            status_msg_finished: String::new(),
        }
    }
}

pub async fn load_storefront_theme(db: &sqlx::MySqlPool, cliente_id: i32) -> StorefrontTheme {
    let _ = sqlx::query(
        "CREATE TABLE IF NOT EXISTS deliv_vitrine_tema (cliente_id INT PRIMARY KEY, config_json TEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    )
    .execute(db)
    .await;

    let raw: Option<String> = sqlx::query_scalar(
        "SELECT config_json FROM deliv_vitrine_tema WHERE cliente_id = ? LIMIT 1",
    )
    .bind(cliente_id)
    .fetch_optional(db)
    .await
    .ok()
    .flatten();

    raw.and_then(|s| serde_json::from_str::<StorefrontTheme>(&s).ok())
        .unwrap_or_default()
}

async fn get_company_theme(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<StorefrontTheme>> {
    let theme = load_storefront_theme(&state.db, claims.cliente_id).await;
    Ok(Json(theme))
}

async fn update_company_theme(
    State(state): State<AppState>,
    claims: Claims,
    Json(payload): Json<StorefrontTheme>,
) -> ApiResult<Json<StorefrontTheme>> {
    let _ = sqlx::query(
        "CREATE TABLE IF NOT EXISTS deliv_vitrine_tema (cliente_id INT PRIMARY KEY, config_json TEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    )
    .execute(&state.db)
    .await;

    let serialized = serde_json::to_string(&payload)
        .map_err(|e| AppError::Internal(format!("Erro ao serializar tema: {e}")))?;

    sqlx::query(
        "INSERT INTO deliv_vitrine_tema (cliente_id, config_json) VALUES (?, ?) ON DUPLICATE KEY UPDATE config_json = VALUES(config_json)",
    )
    .bind(claims.cliente_id)
    .bind(serialized)
    .execute(&state.db)
    .await?;

    Ok(Json(payload))
}

// ---------------- VENDEDORES ----------------
#[derive(FromRow, Serialize)]
struct SellerDto {
    vend_id: i32,
    vend_nome: String,
    #[sqlx(rename = "vend_whatsApp")]
    vend_whatsapp: Option<String>,
    vend_ativo: i32,
}

#[derive(Deserialize)]
struct SellerPayload {
    vend_nome: String,
    vend_whatsapp: Option<String>,
    vend_ativo: Option<i32>,
}

async fn list_sellers(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<SellerDto>>> {
    let rows = sqlx::query_as::<_, SellerDto>(
        "SELECT vend_id, vend_nome, vend_whatsApp, CAST(vend_ativo AS SIGNED) AS vend_ativo FROM deliv_vendedor WHERE vend_cliente_id = ? ORDER BY vend_nome ASC",
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

async fn create_seller(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<SellerPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    if p.vend_nome.trim().is_empty() {
        return Err(AppError::BadRequest("Nome do vendedor obrigatório".into()));
    }
    let res = sqlx::query(
        "INSERT INTO deliv_vendedor (vend_cliente_id, vend_nome, vend_whatsApp, vend_ativo) VALUES (?, ?, ?, 1)",
    )
    .bind(claims.cliente_id)
    .bind(p.vend_nome.trim())
    .bind(p.vend_whatsapp.unwrap_or_default())
    .execute(&state.db)
    .await?;
    Ok(Json(serde_json::json!({ "vend_id": res.last_insert_id() })))
}

async fn update_seller(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(p): Json<SellerPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query(
        "UPDATE deliv_vendedor SET vend_nome = ?, vend_whatsApp = ?, vend_ativo = ? WHERE vend_id = ? AND vend_cliente_id = ?",
    )
    .bind(p.vend_nome.trim())
    .bind(p.vend_whatsapp.unwrap_or_default())
    .bind(p.vend_ativo.unwrap_or(1))
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn delete_seller(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query("DELETE FROM deliv_vendedor WHERE vend_id = ? AND vend_cliente_id = ?")
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

// ---------------- MASTER: GESTÃO DE CLIENTES ----------------
#[derive(FromRow, Serialize)]
struct MasterClientDto {
    id: i32,
    nome: String,
    sigla: String,
    email: Option<String>,
    whatsapp: Option<String>,
    cidade: Option<String>,
    estado: Option<String>,
    ativo: i32,
    username: Option<String>,
}

#[derive(Deserialize)]
struct MasterCreateClientPayload {
    nome: String,
    sigla: String,
    email: Option<String>,
    whatsapp: Option<String>,
    cidade: Option<String>,
    estado: Option<String>,
    username: String,
    password: String,
}

async fn master_list_clients(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<MasterClientDto>>> {
    if claims.role != "master" {
        return Err(AppError::Forbidden("Acesso restrito ao perfil Master".into()));
    }
    let rows = sqlx::query_as::<_, MasterClientDto>(
        r#"
        SELECT dc.id, dc.nome, dc.sigla, dc.email, dc.whatsapp, dc.cidade, dc.estado, dc.ativo, duc.username
        FROM deliv_cliente AS dc
        LEFT JOIN deliv_user_cliente AS duc ON (duc.cliente_id = dc.id AND duc.role != 'master')
        ORDER BY dc.ativo DESC, dc.nome ASC
        "#,
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

async fn master_create_client(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<MasterCreateClientPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    if claims.role != "master" {
        return Err(AppError::Forbidden("Acesso restrito ao perfil Master".into()));
    }
    let sigla = p.sigla.trim().to_lowercase();
    if p.nome.trim().is_empty() || sigla.is_empty() || p.username.trim().is_empty() || p.password.is_empty() {
        return Err(AppError::BadRequest("Preencha nome, sigla, usuário e senha".into()));
    }

    let mut tx = state.db.begin().await?;
    let res = sqlx::query(
        "INSERT INTO deliv_cliente (nome, sigla, email, whatsapp, cidade, estado, ativo) VALUES (?, ?, ?, ?, ?, ?, 1)",
    )
    .bind(p.nome.trim())
    .bind(&sigla)
    .bind(p.email.unwrap_or_default())
    .bind(p.whatsapp.unwrap_or_default())
    .bind(p.cidade.unwrap_or_else(|| "Fortaleza".into()))
    .bind(p.estado.unwrap_or_else(|| "CE".into()))
    .execute(&mut *tx)
    .await?;

    let client_id = res.last_insert_id() as i32;

    sqlx::query(
        "INSERT INTO deliv_user_cliente (cliente_id, username, password, role) VALUES (?, ?, ?, 'client')",
    )
    .bind(client_id)
    .bind(p.username.trim())
    .bind(md5_hex(&p.password))
    .execute(&mut *tx)
    .await?;

    sqlx::query("INSERT IGNORE INTO deliv_sequencial_pedidos (seq_cliente_id, seq_atual) VALUES (?, 1)")
        .bind(client_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("INSERT IGNORE INTO deliv_dados_entrega (de_cliente_id) VALUES (?)")
        .bind(client_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("INSERT IGNORE INTO deliv_funcionamento (func_cliente_id) VALUES (?)")
        .bind(client_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(Json(serde_json::json!({ "id": client_id })))
}

async fn master_toggle_client(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
) -> ApiResult<Json<serde_json::Value>> {
    if claims.role != "master" {
        return Err(AppError::Forbidden("Acesso restrito ao perfil Master".into()));
    }
    sqlx::query("UPDATE deliv_cliente SET ativo = IF(ativo = 1, 0, 1) WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

// ---------------- SEGURANÇA & ANTIFRAUDE ----------------

pub async fn ensure_security_tables(db: &sqlx::MySqlPool) {
    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_security_config (
            cliente_id INT PRIMARY KEY,
            pin_hash VARCHAR(128) NOT NULL DEFAULT '',
            pin_add_table_hash VARCHAR(128) NOT NULL DEFAULT '',
            pin_edit_table_hash VARCHAR(128) NOT NULL DEFAULT '',
            pin_cancel_order_hash VARCHAR(128) NOT NULL DEFAULT '',
            pin_close_table_hash VARCHAR(128) NOT NULL DEFAULT '',
            require_pin_cancel_order TINYINT(1) NOT NULL DEFAULT 1,
            require_pin_edit_table_item TINYINT(1) NOT NULL DEFAULT 1,
            require_pin_add_table_item TINYINT(1) NOT NULL DEFAULT 1,
            require_pin_close_table TINYINT(1) NOT NULL DEFAULT 0,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;

    for col in [
        "pin_add_table_hash",
        "pin_edit_table_hash",
        "pin_cancel_order_hash",
        "pin_close_table_hash",
        "pin_manager_vault",
        "pin_salon_vault",
        "vault_pin_hash",
        "recovery_code_hash",
    ] {
        let sql = format!(
            "ALTER TABLE deliv_security_config ADD COLUMN IF NOT EXISTS {col} VARCHAR(255) NOT NULL DEFAULT ''"
        );
        let _ = sqlx::query(&sql).execute(db).await;
    }

    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_security_operators (
            id INT AUTO_INCREMENT PRIMARY KEY,
            cliente_id INT NOT NULL,
            nome VARCHAR(100) NOT NULL,
            cargo VARCHAR(60) NOT NULL DEFAULT 'Operador',
            pin_hash VARCHAR(128) NOT NULL,
            pin_vault VARCHAR(255) NOT NULL DEFAULT '',
            can_add_table TINYINT(1) NOT NULL DEFAULT 1,
            can_edit_table TINYINT(1) NOT NULL DEFAULT 0,
            can_cancel_order TINYINT(1) NOT NULL DEFAULT 0,
            can_close_table TINYINT(1) NOT NULL DEFAULT 0,
            ativo TINYINT(1) NOT NULL DEFAULT 1,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            INDEX idx_sec_op_cliente (cliente_id, ativo)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;

    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_security_audit (
            id BIGINT AUTO_INCREMENT PRIMARY KEY,
            cliente_id INT NOT NULL,
            user_id INT NOT NULL DEFAULT 0,
            action VARCHAR(64) NOT NULL,
            target_ref VARCHAR(120) NOT NULL DEFAULT '',
            details TEXT,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            INDEX idx_sec_audit_cliente (cliente_id, created_at)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;
}

fn hash_security_pin(cliente_id: i32, scope: &str, raw_pin: &str) -> String {
    let salted = format!("fortal_antifraud_v3:{}:{}:{}", cliente_id, scope, raw_pin.trim());
    md5_hex(&salted)
}

fn hash_legacy_pin(cliente_id: i32, raw_pin: &str) -> String {
    let salted = format!("fortal_antifraud_v2:{}:{}", cliente_id, raw_pin.trim());
    md5_hex(&salted)
}

fn vault_seal(cliente_id: i32, plain: &str) -> String {
    let trimmed = plain.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let key = md5_hex(&format!("fortal_vault_key_v1:{cliente_id}"));
    let key_bytes = key.as_bytes();
    let mut out = String::with_capacity(trimmed.len() * 2);
    for (i, b) in trimmed.as_bytes().iter().enumerate() {
        let x = b ^ key_bytes[i % key_bytes.len()];
        out.push_str(&format!("{x:02x}"));
    }
    out
}

fn vault_unseal(cliente_id: i32, sealed: &str) -> String {
    let s = sealed.trim();
    if s.is_empty() || s.len() % 2 != 0 {
        return String::new();
    }
    let key = md5_hex(&format!("fortal_vault_key_v1:{cliente_id}"));
    let key_bytes = key.as_bytes();
    let mut bytes = Vec::with_capacity(s.len() / 2);
    for i in (0..s.len()).step_by(2) {
        let Ok(v) = u8::from_str_radix(&s[i..i + 2], 16) else {
            return String::new();
        };
        bytes.push(v ^ key_bytes[(i / 2) % key_bytes.len()]);
    }
    String::from_utf8(bytes).unwrap_or_default()
}

fn generate_recovery_code(cliente_id: i32) -> String {
    let now_nanos = Local::now().timestamp_nanos_opt().unwrap_or(0);
    let raw = md5_hex(&format!("fortal_rec:{cliente_id}:{now_nanos}")).to_uppercase();
    format!("FORTAL-{}-{}", &raw[0..4], &raw[4..8])
}

fn hash_operator_pin(cliente_id: i32, raw_pin: &str) -> String {
    md5_hex(&format!("fortal_op_v1:{}:{}", cliente_id, raw_pin.trim()))
}

fn hash_vault_pin(cliente_id: i32, raw_pin: &str) -> String {
    md5_hex(&format!("fortal_vault_pin_v1:{}:{}", cliente_id, raw_pin.trim()))
}

fn hash_recovery_code(cliente_id: i32, raw_code: &str) -> String {
    let norm: String = raw_code
        .trim()
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let stripped = norm.strip_prefix("FORTAL").unwrap_or(&norm);
    md5_hex(&format!("fortal_recovery_v1:{}:{}", cliente_id, stripped))
}

#[derive(FromRow)]
struct SecurityOperatorRow {
    id: i32,
    nome: String,
    cargo: String,
    pin_hash: String,
    pin_vault: String,
    can_add_table: i32,
    can_edit_table: i32,
    can_cancel_order: i32,
    can_close_table: i32,
    ativo: i32,
}

#[derive(FromRow)]
struct SecurityConfigRow {
    pin_hash: String,
    vault_pin_hash: String,
    pin_add_table_hash: String,
    pin_edit_table_hash: String,
    pin_cancel_order_hash: String,
    pin_close_table_hash: String,
    require_pin_cancel_order: i32,
    require_pin_edit_table_item: i32,
    require_pin_add_table_item: i32,
    require_pin_close_table: i32,
}

#[derive(FromRow, Serialize)]
struct SecurityAuditRow {
    id: i64,
    action: String,
    target_ref: String,
    details: Option<String>,
    created_at: String,
}

async fn log_security_audit(
    db: &sqlx::MySqlPool,
    cliente_id: i32,
    user_id: i32,
    action: &str,
    target_ref: &str,
    details: &str,
) {
    let _ = sqlx::query(
        "INSERT INTO deliv_security_audit (cliente_id, user_id, action, target_ref, details) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(cliente_id)
    .bind(user_id)
    .bind(action)
    .bind(target_ref)
    .bind(details)
    .execute(db)
    .await;
}

pub async fn verify_action_pin(
    db: &sqlx::MySqlPool,
    cliente_id: i32,
    user_id: i32,
    action_key: &str,
    provided_pin: Option<&str>,
    target_ref: &str,
    details: &str,
) -> ApiResult<()> {
    ensure_security_tables(db).await;

    let cfg = sqlx::query_as::<_, SecurityConfigRow>(
        r#"
        SELECT pin_hash,
               COALESCE(vault_pin_hash, '') AS vault_pin_hash,
               COALESCE(pin_add_table_hash, '') AS pin_add_table_hash,
               COALESCE(pin_edit_table_hash, '') AS pin_edit_table_hash,
               COALESCE(pin_cancel_order_hash, '') AS pin_cancel_order_hash,
               COALESCE(pin_close_table_hash, '') AS pin_close_table_hash,
               CAST(require_pin_cancel_order AS SIGNED) AS require_pin_cancel_order,
               CAST(require_pin_edit_table_item AS SIGNED) AS require_pin_edit_table_item,
               CAST(require_pin_add_table_item AS SIGNED) AS require_pin_add_table_item,
               CAST(require_pin_close_table AS SIGNED) AS require_pin_close_table
        FROM deliv_security_config
        WHERE cliente_id = ?
        LIMIT 1
        "#,
    )
    .bind(cliente_id)
    .fetch_optional(db)
    .await?;

    let (audit_action, area_label) = match action_key {
        "cancel_order" => ("CANCELAR_PEDIDO", "cancelamento de pedidos"),
        "edit_table_item" => ("EDITAR_ITEM_MESA", "alteração/exclusão de itens da mesa"),
        "add_table_item" => ("ADICIONAR_ITEM_MESA", "lançamento manual na mesa"),
        "close_table" => ("FECHAR_MESA", "fechamento de conta da mesa"),
        _ => ("ACAO_PROTEGIDA", "esta área"),
    };

    let operators = sqlx::query_as::<_, SecurityOperatorRow>(
        r#"
        SELECT id, nome, cargo, pin_hash, COALESCE(pin_vault, '') AS pin_vault,
               CAST(can_add_table AS SIGNED) AS can_add_table,
               CAST(can_edit_table AS SIGNED) AS can_edit_table,
               CAST(can_cancel_order AS SIGNED) AS can_cancel_order,
               CAST(can_close_table AS SIGNED) AS can_close_table,
               CAST(ativo AS SIGNED) AS ativo
        FROM deliv_security_operators
        WHERE cliente_id = ? AND ativo = 1
        "#,
    )
    .bind(cliente_id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    // Autorização agora é controlada pelos Perfis de Acesso & Permissões do usuário logado.
    // Registra a auditoria da ação sem exigir senha/PIN adicional.
    let _ = (action_key, area_label, provided_pin, cfg, operators);
    log_security_audit(
        db,
        cliente_id,
        user_id,
        audit_action,
        target_ref,
        &format!("{details} [Autorizado via Perfil]"),
    )
    .await;
    Ok(())
}

async fn get_security_config(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Value>> {
    ensure_security_tables(&state.db).await;

    let cfg = sqlx::query_as::<_, SecurityConfigRow>(
        r#"
        SELECT pin_hash,
               COALESCE(vault_pin_hash, '') AS vault_pin_hash,
               COALESCE(pin_add_table_hash, '') AS pin_add_table_hash,
               COALESCE(pin_edit_table_hash, '') AS pin_edit_table_hash,
               COALESCE(pin_cancel_order_hash, '') AS pin_cancel_order_hash,
               COALESCE(pin_close_table_hash, '') AS pin_close_table_hash,
               CAST(require_pin_cancel_order AS SIGNED) AS require_pin_cancel_order,
               CAST(require_pin_edit_table_item AS SIGNED) AS require_pin_edit_table_item,
               CAST(require_pin_add_table_item AS SIGNED) AS require_pin_add_table_item,
               CAST(require_pin_close_table AS SIGNED) AS require_pin_close_table
        FROM deliv_security_config
        WHERE cliente_id = ?
        LIMIT 1
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;

    let login_username: String = sqlx::query_scalar(
        "SELECT username FROM deliv_user_cliente WHERE id = ? LIMIT 1",
    )
    .bind(claims.sub)
    .fetch_optional(&state.db)
    .await?
    .unwrap_or_default();

    let operators_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM deliv_security_operators WHERE cliente_id = ? AND ativo = 1",
    )
    .bind(claims.cliente_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);

    let logs = sqlx::query_as::<_, SecurityAuditRow>(
        r#"
        SELECT id, action, target_ref, details,
               DATE_FORMAT(created_at, '%d/%m/%Y %H:%i:%s') AS created_at
        FROM deliv_security_audit
        WHERE cliente_id = ?
        ORDER BY id DESC
        LIMIT 30
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let (
        has_vault,
        has_legacy,
        has_add,
        has_edit,
        has_cancel,
        has_close,
        req_cancel,
        req_edit,
        req_add,
        req_close,
    ) = match cfg {
        Some(c) => (
            !c.vault_pin_hash.trim().is_empty(),
            !c.pin_hash.trim().is_empty(),
            !c.pin_add_table_hash.trim().is_empty(),
            !c.pin_edit_table_hash.trim().is_empty(),
            !c.pin_cancel_order_hash.trim().is_empty(),
            !c.pin_close_table_hash.trim().is_empty(),
            c.require_pin_cancel_order == 1,
            c.require_pin_edit_table_item == 1,
            c.require_pin_add_table_item == 1,
            c.require_pin_close_table == 1,
        ),
        None => (false, false, false, false, false, false, true, true, true, false),
    };

    let any_pin = has_vault || operators_count > 0 || has_legacy || has_add || has_edit || has_cancel || has_close;

    Ok(Json(json!({
        "has_vault_pin": has_vault,
        "has_pin": any_pin,
        "has_pin_add_table": has_vault || operators_count > 0 || has_add || has_legacy,
        "has_pin_edit_table": has_vault || operators_count > 0 || has_edit || has_legacy,
        "has_pin_cancel_order": has_vault || operators_count > 0 || has_cancel || has_legacy,
        "has_pin_close_table": has_vault || operators_count > 0 || has_close || has_legacy,
        "require_pin_cancel_order": false,
        "require_pin_edit_table_item": false,
        "require_pin_add_table_item": false,
        "require_pin_close_table": false,
        "operators_count": operators_count,
        "login_username": login_username,
        "recent_logs": logs,
    })))
}

async fn verify_vault_access(
    db: &sqlx::MySqlPool,
    cliente_id: i32,
    user_id: i32,
    provided_vault_pin: &str,
) -> ApiResult<()> {
    ensure_security_tables(db).await;
    let stored_hash: Option<String> = sqlx::query_scalar(
        "SELECT COALESCE(vault_pin_hash, '') FROM deliv_security_config WHERE cliente_id = ? LIMIT 1",
    )
    .bind(cliente_id)
    .fetch_optional(db)
    .await?;

    let expected = stored_hash.unwrap_or_default();
    if expected.trim().is_empty() {
        return Err(AppError::Forbidden(
            "Configure primeiro a Senha do Cofre de Segurança.".into(),
        ));
    }
    if hash_vault_pin(cliente_id, provided_vault_pin) != expected.trim() {
        log_security_audit(
            db,
            cliente_id,
            user_id,
            "SENHA_INCORRETA",
            "Cofre de Segurança",
            "Tentativa bloqueada de acessar ou alterar o Cofre de Senhas",
        )
        .await;
        return Err(AppError::Forbidden(
            "Senha do Cofre incorreta. Tentativa bloqueada e registrada na auditoria.".into(),
        ));
    }
    Ok(())
}

async fn load_unsealed_operators(db: &sqlx::MySqlPool, cliente_id: i32) -> Vec<Value> {
    let rows = sqlx::query_as::<_, SecurityOperatorRow>(
        r#"
        SELECT id, nome, cargo, pin_hash, COALESCE(pin_vault, '') AS pin_vault,
               CAST(can_add_table AS SIGNED) AS can_add_table,
               CAST(can_edit_table AS SIGNED) AS can_edit_table,
               CAST(can_cancel_order AS SIGNED) AS can_cancel_order,
               CAST(can_close_table AS SIGNED) AS can_close_table,
               CAST(ativo AS SIGNED) AS ativo
        FROM deliv_security_operators
        WHERE cliente_id = ?
        ORDER BY id ASC
        "#,
    )
    .bind(cliente_id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    rows.into_iter()
        .map(|op| {
            json!({
                "id": op.id,
                "nome": op.nome,
                "cargo": op.cargo,
                "pin": vault_unseal(cliente_id, &op.pin_vault),
                "can_add_table": op.can_add_table == 1,
                "can_edit_table": op.can_edit_table == 1,
                "can_cancel_order": op.can_cancel_order == 1,
                "can_close_table": op.can_close_table == 1,
                "ativo": op.ativo == 1,
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct SetupVaultPayload {
    vault_pin: String,
}

async fn setup_security_vault(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<SetupVaultPayload>,
) -> ApiResult<Json<Value>> {
    ensure_security_tables(&state.db).await;

    let existing_hash: Option<String> = sqlx::query_scalar(
        "SELECT COALESCE(vault_pin_hash, '') FROM deliv_security_config WHERE cliente_id = ? LIMIT 1",
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;

    if existing_hash.map(|s| !s.trim().is_empty()).unwrap_or(false) {
        return Err(AppError::BadRequest(
            "O Cofre de Segurança já foi configurado. Use sua senha do cofre ou o Código de Recuperação.".into(),
        ));
    }

    let vp = p.vault_pin.trim();
    if vp.len() < 4 || vp.len() > 24 {
        return Err(AppError::BadRequest(
            "A Senha do Cofre deve ter entre 4 e 24 caracteres.".into(),
        ));
    }

    let v_hash = hash_vault_pin(claims.cliente_id, vp);
    let rec_code = generate_recovery_code(claims.cliente_id);
    let rec_hash = hash_recovery_code(claims.cliente_id, &rec_code);

    sqlx::query(
        r#"
        INSERT INTO deliv_security_config
            (cliente_id, vault_pin_hash, recovery_code_hash,
             require_pin_cancel_order, require_pin_edit_table_item,
             require_pin_add_table_item, require_pin_close_table)
        VALUES (?, ?, ?, 1, 1, 1, 1)
        ON DUPLICATE KEY UPDATE
            vault_pin_hash = VALUES(vault_pin_hash),
            recovery_code_hash = VALUES(recovery_code_hash)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(&v_hash)
    .bind(&rec_hash)
    .execute(&state.db)
    .await?;

    log_security_audit(
        &state.db,
        claims.cliente_id,
        claims.sub,
        "COFRE_CRIADO",
        "Cofre de Segurança",
        "Senha independente do Cofre criada e Código de Recuperação gerado",
    )
    .await;

    let operators = load_unsealed_operators(&state.db, claims.cliente_id).await;
    Ok(Json(json!({
        "unlocked": true,
        "recovery_code": rec_code,
        "operators": operators,
    })))
}

#[derive(Deserialize)]
struct RecoverVaultPayload {
    recovery_code: String,
    new_vault_pin: String,
}

async fn recover_security_vault(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<RecoverVaultPayload>,
) -> ApiResult<Json<Value>> {
    ensure_security_tables(&state.db).await;

    let stored_rec: Option<String> = sqlx::query_scalar(
        "SELECT COALESCE(recovery_code_hash, '') FROM deliv_security_config WHERE cliente_id = ? LIMIT 1",
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;

    let expected_rec = stored_rec.unwrap_or_default();
    if expected_rec.trim().is_empty()
        || hash_recovery_code(claims.cliente_id, &p.recovery_code) != expected_rec.trim()
    {
        log_security_audit(
            &state.db,
            claims.cliente_id,
            claims.sub,
            "SENHA_INCORRETA",
            "Recuperação do Cofre",
            "Tentativa de recuperação com Código de Backup inválido",
        )
        .await;
        return Err(AppError::Forbidden(
            "Código de Recuperação inválido. Caso tenha perdido, solicite reset ao suporte Master.".into(),
        ));
    }

    let np = p.new_vault_pin.trim();
    if np.len() < 4 || np.len() > 24 {
        return Err(AppError::BadRequest(
            "A nova Senha do Cofre deve ter entre 4 e 24 caracteres.".into(),
        ));
    }

    let next_v_hash = hash_vault_pin(claims.cliente_id, np);
    let fresh_rec = generate_recovery_code(claims.cliente_id);
    let fresh_rec_hash = hash_recovery_code(claims.cliente_id, &fresh_rec);

    sqlx::query(
        "UPDATE deliv_security_config SET vault_pin_hash = ?, recovery_code_hash = ? WHERE cliente_id = ?",
    )
    .bind(&next_v_hash)
    .bind(&fresh_rec_hash)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    log_security_audit(
        &state.db,
        claims.cliente_id,
        claims.sub,
        "COFRE_RECUPERADO",
        "Cofre de Segurança",
        "Senha do Cofre redefinida via Código de Recuperação (novo código gerado)",
    )
    .await;

    let operators = load_unsealed_operators(&state.db, claims.cliente_id).await;
    Ok(Json(json!({
        "unlocked": true,
        "new_recovery_code": fresh_rec,
        "operators": operators,
    })))
}

#[derive(Deserialize)]
struct CreateOperatorPayload {
    vault_pin: String,
    nome: String,
    cargo: String,
    pin: String,
    can_add_table: bool,
    can_edit_table: bool,
    can_cancel_order: bool,
    can_close_table: bool,
}

async fn create_security_operator(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<CreateOperatorPayload>,
) -> ApiResult<Json<Value>> {
    verify_vault_access(&state.db, claims.cliente_id, claims.sub, &p.vault_pin).await?;

    let nome = p.nome.trim();
    let cargo = if p.cargo.trim().is_empty() { "Operador" } else { p.cargo.trim() };
    let pin = p.pin.trim();
    if nome.len() < 2 {
        return Err(AppError::BadRequest("Informe o nome do operador.".into()));
    }
    if pin.len() < 4 || pin.len() > 20 {
        return Err(AppError::BadRequest("O PIN do operador deve ter entre 4 e 20 caracteres.".into()));
    }

    let op_hash = hash_operator_pin(claims.cliente_id, pin);
    let dup: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM deliv_security_operators WHERE cliente_id = ? AND pin_hash = ?",
    )
    .bind(claims.cliente_id)
    .bind(&op_hash)
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);
    if dup > 0 {
        return Err(AppError::BadRequest(
            "Já existe outro operador usando este mesmo PIN. Escolha um PIN único para identificar quem fez cada ação.".into(),
        ));
    }

    let sealed = vault_seal(claims.cliente_id, pin);
    sqlx::query(
        r#"
        INSERT INTO deliv_security_operators
            (cliente_id, nome, cargo, pin_hash, pin_vault,
             can_add_table, can_edit_table, can_cancel_order, can_close_table, ativo)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 1)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(nome)
    .bind(cargo)
    .bind(&op_hash)
    .bind(&sealed)
    .bind(if p.can_add_table { 1 } else { 0 })
    .bind(if p.can_edit_table { 1 } else { 0 })
    .bind(if p.can_cancel_order { 1 } else { 0 })
    .bind(if p.can_close_table { 1 } else { 0 })
    .execute(&state.db)
    .await?;

    log_security_audit(
        &state.db,
        claims.cliente_id,
        claims.sub,
        "OPERADOR_CRIADO",
        nome,
        &format!("Operador {nome} ({cargo}) cadastrado com PIN individual"),
    )
    .await;

    let operators = load_unsealed_operators(&state.db, claims.cliente_id).await;
    Ok(Json(json!({ "ok": true, "operators": operators })))
}

#[derive(Deserialize)]
struct UpdateOperatorPayload {
    vault_pin: String,
    nome: Option<String>,
    cargo: Option<String>,
    pin: Option<String>,
    can_add_table: bool,
    can_edit_table: bool,
    can_cancel_order: bool,
    can_close_table: bool,
    ativo: bool,
}

async fn update_security_operator(
    State(state): State<AppState>,
    claims: Claims,
    Path(op_id): Path<i32>,
    Json(p): Json<UpdateOperatorPayload>,
) -> ApiResult<Json<Value>> {
    verify_vault_access(&state.db, claims.cliente_id, claims.sub, &p.vault_pin).await?;

    if let Some(new_pin) = p.pin.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if new_pin.len() < 4 || new_pin.len() > 20 {
            return Err(AppError::BadRequest("O PIN deve ter entre 4 e 20 caracteres.".into()));
        }
        let op_hash = hash_operator_pin(claims.cliente_id, new_pin);
        let dup: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM deliv_security_operators WHERE cliente_id = ? AND pin_hash = ? AND id != ?",
        )
        .bind(claims.cliente_id)
        .bind(&op_hash)
        .bind(op_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);
        if dup > 0 {
            return Err(AppError::BadRequest("Outro operador já usa este PIN.".into()));
        }
        let sealed = vault_seal(claims.cliente_id, new_pin);
        sqlx::query(
            "UPDATE deliv_security_operators SET pin_hash = ?, pin_vault = ? WHERE id = ? AND cliente_id = ?",
        )
        .bind(&op_hash)
        .bind(&sealed)
        .bind(op_id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    }

    sqlx::query(
        r#"
        UPDATE deliv_security_operators
        SET nome = COALESCE(NULLIF(?, ''), nome),
            cargo = COALESCE(NULLIF(?, ''), cargo),
            can_add_table = ?,
            can_edit_table = ?,
            can_cancel_order = ?,
            can_close_table = ?,
            ativo = ?
        WHERE id = ? AND cliente_id = ?
        "#,
    )
    .bind(p.nome.as_deref().unwrap_or("").trim())
    .bind(p.cargo.as_deref().unwrap_or("").trim())
    .bind(if p.can_add_table { 1 } else { 0 })
    .bind(if p.can_edit_table { 1 } else { 0 })
    .bind(if p.can_cancel_order { 1 } else { 0 })
    .bind(if p.can_close_table { 1 } else { 0 })
    .bind(if p.ativo { 1 } else { 0 })
    .bind(op_id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    let operators = load_unsealed_operators(&state.db, claims.cliente_id).await;
    Ok(Json(json!({ "ok": true, "operators": operators })))
}

#[derive(Deserialize)]
struct DeleteOperatorPayload {
    vault_pin: String,
}

async fn delete_security_operator(
    State(state): State<AppState>,
    claims: Claims,
    Path(op_id): Path<i32>,
    Json(p): Json<DeleteOperatorPayload>,
) -> ApiResult<Json<Value>> {
    verify_vault_access(&state.db, claims.cliente_id, claims.sub, &p.vault_pin).await?;

    let nome: String = sqlx::query_scalar(
        "SELECT nome FROM deliv_security_operators WHERE id = ? AND cliente_id = ? LIMIT 1",
    )
    .bind(op_id)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .unwrap_or_else(|| format!("Operador #{op_id}"));

    sqlx::query("DELETE FROM deliv_security_operators WHERE id = ? AND cliente_id = ?")
        .bind(op_id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;

    log_security_audit(
        &state.db,
        claims.cliente_id,
        claims.sub,
        "OPERADOR_REMOVIDO",
        &nome,
        "Operador removido do Cofre de Segurança",
    )
    .await;

    let operators = load_unsealed_operators(&state.db, claims.cliente_id).await;
    Ok(Json(json!({ "ok": true, "operators": operators })))
}

async fn master_reset_client_security(
    State(state): State<AppState>,
    claims: Claims,
    Path(target_cliente_id): Path<i32>,
) -> ApiResult<Json<Value>> {
    if claims.role != "master" {
        return Err(AppError::Forbidden("Acesso restrito ao perfil Master".into()));
    }
    ensure_security_tables(&state.db).await;
    sqlx::query(
        "UPDATE deliv_security_config SET vault_pin_hash = '', recovery_code_hash = '' WHERE cliente_id = ?",
    )
    .bind(target_cliente_id)
    .execute(&state.db)
    .await?;

    log_security_audit(
        &state.db,
        target_cliente_id,
        claims.sub,
        "RESET_MASTER",
        "Cofre de Segurança",
        "Senha do Cofre resetada pelo suporte Master para novo cadastro",
    )
    .await;

    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct UpdateSecurityPayload {
    vault_pin: String,
    new_vault_pin: Option<String>,
    require_pin_cancel_order: bool,
    require_pin_edit_table_item: bool,
    require_pin_add_table_item: bool,
    require_pin_close_table: bool,
}

async fn update_security_config(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<UpdateSecurityPayload>,
) -> ApiResult<Json<Value>> {
    verify_vault_access(&state.db, claims.cliente_id, claims.sub, &p.vault_pin).await?;

    if let Some(nvp) = p.new_vault_pin.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if nvp.len() < 4 || nvp.len() > 24 {
            return Err(AppError::BadRequest(
                "A nova Senha do Cofre deve ter entre 4 e 24 caracteres.".into(),
            ));
        }
        let next_hash = hash_vault_pin(claims.cliente_id, nvp);
        // Mantém o mesmo Código de Recuperação que o proprietário já guardou!
        sqlx::query("UPDATE deliv_security_config SET vault_pin_hash = ? WHERE cliente_id = ?")
            .bind(&next_hash)
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await?;
    }

    sqlx::query(
        r#"
        UPDATE deliv_security_config
        SET require_pin_cancel_order = ?,
            require_pin_edit_table_item = ?,
            require_pin_add_table_item = ?,
            require_pin_close_table = ?
        WHERE cliente_id = ?
        "#,
    )
    .bind(if p.require_pin_cancel_order { 1 } else { 0 })
    .bind(if p.require_pin_edit_table_item { 1 } else { 0 })
    .bind(if p.require_pin_add_table_item { 1 } else { 0 })
    .bind(if p.require_pin_close_table { 1 } else { 0 })
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    log_security_audit(
        &state.db,
        claims.cliente_id,
        claims.sub,
        "CONFIG_SEGURANCA",
        "Cofre de Segurança",
        if p.new_vault_pin.as_deref().map(str::trim).filter(|s| !s.is_empty()).is_some() {
            "Senha do Cofre e regras atualizadas (Código de Recuperação mantido)"
        } else {
            "Regras de proteção antifraude atualizadas"
        },
    )
    .await;

    Ok(Json(json!({
        "ok": true,
        "new_recovery_code": Value::Null,
    })))
}

#[derive(Deserialize)]
struct UnlockVaultPayload {
    vault_pin: String,
}

async fn unlock_security_vault(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<UnlockVaultPayload>,
) -> ApiResult<Json<Value>> {
    verify_vault_access(&state.db, claims.cliente_id, claims.sub, &p.vault_pin).await?;
    let operators = load_unsealed_operators(&state.db, claims.cliente_id).await;
    Ok(Json(json!({
        "unlocked": true,
        "operators": operators,
    })))
}

#[derive(Deserialize)]
struct VerifyPinPayload {
    action_key: Option<String>,
    pin: String,
}

async fn verify_security_pin_route(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<VerifyPinPayload>,
) -> ApiResult<Json<Value>> {
    let key = p.action_key.as_deref().unwrap_or("cancel_order");
    verify_action_pin(
        &state.db,
        claims.cliente_id,
        claims.sub,
        key,
        Some(&p.pin),
        "Verificação manual",
        "Validação de senha por área",
    )
    .await?;
    Ok(Json(json!({ "valid": true })))
}
