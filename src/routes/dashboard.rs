use axum::{
    extract::{Path, Query, State},
    routing::{get, patch},
    Json, Router,
};
use chrono::{Datelike, Local, NaiveDateTime};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::{
    auth::Claims,
    error::{ApiResult, AppError},
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/header-stats", get(header_stats))
        .route("/dashboard", get(dashboard_stats))
        .route("/bairros/{id}/coords", patch(save_bairro_coords))
        .route("/logistics", get(logistics_summary))
        .route(
            "/logistics/schedule",
            get(logistics_schedule).put(upsert_logistics_schedule),
        )
        .route("/orders/{pedido_num}/logistics", patch(assign_logistics))
        .route("/orders/{pedido_num}/logistics-paid", patch(mark_ride_paid))
}

#[derive(FromRow)]
struct TotalsRow {
    total_cents: i64,
    qtd: i64,
}

#[derive(Serialize)]
struct HeaderStatsDto {
    total_cents: i64,
    qtd: i64,
}

async fn header_stats(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<HeaderStatsDto>> {
    let row = sqlx::query_as::<_, TotalsRow>(
        r#"
        SELECT CAST(IFNULL(SUM(total), 0) AS SIGNED) AS total_cents,
               COUNT(*) AS qtd
        FROM deliv_pedidos
        WHERE cliente_id = ?
          AND DATE(data_pedido) = CURDATE()
          AND status != 5
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_one(&state.db)
    .await?;

    Ok(Json(HeaderStatsDto {
        total_cents: row.total_cents,
        qtd: row.qtd,
    }))
}

#[derive(Deserialize)]
struct PeriodQuery {
    periodo: Option<String>,
}

#[derive(Serialize)]
struct SummaryPeriod {
    total_cents: i64,
    qtd: i64,
}

#[derive(Serialize)]
struct DashboardSummary {
    today: SummaryPeriod,
    month: SummaryPeriod,
    ticket_medio_cents: i64,
    projecao_cents: i64,
}

#[derive(FromRow, Serialize)]
struct MonthlyPoint {
    mes_ano: String,
    total_cents: i64,
    qtd: i64,
}

#[derive(FromRow, Serialize)]
struct NeighborhoodRank {
    bairro_id: Option<i32>,
    bairro: String,
    total_cents: i64,
    qtd: i64,
    lat: Option<String>,
    lng: Option<String>,
}

#[derive(FromRow)]
struct CityStateRow {
    cidade: Option<String>,
    estado: Option<String>,
}

#[derive(Serialize)]
struct DashboardDto {
    periodo: String,
    updated_at: String,
    store_city: String,
    store_state: String,
    summary: DashboardSummary,
    evolution: Vec<MonthlyPoint>,
    bairros: Vec<NeighborhoodRank>,
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let next_month = if month == 12 {
        chrono::NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        chrono::NaiveDate::from_ymd_opt(year, month + 1, 1)
    };
    let this_month = chrono::NaiveDate::from_ymd_opt(year, month, 1);
    match (this_month, next_month) {
        (Some(a), Some(b)) => (b - a).num_days() as u32,
        _ => 30,
    }
}

async fn dashboard_stats(
    State(state): State<AppState>,
    claims: Claims,
    Query(q): Query<PeriodQuery>,
) -> ApiResult<Json<DashboardDto>> {
    let periodo = q.periodo.unwrap_or_else(|| "month".into());

    // Today summary
    let today = sqlx::query_as::<_, TotalsRow>(
        r#"
        SELECT CAST(IFNULL(SUM(total), 0) AS SIGNED) AS total_cents, COUNT(*) AS qtd
        FROM deliv_pedidos
        WHERE cliente_id = ? AND status != 5 AND DATE(data_pedido) = CURDATE()
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_one(&state.db)
    .await?;

    // Current month summary
    let month = sqlx::query_as::<_, TotalsRow>(
        r#"
        SELECT CAST(IFNULL(SUM(total), 0) AS SIGNED) AS total_cents, COUNT(*) AS qtd
        FROM deliv_pedidos
        WHERE cliente_id = ? AND status != 5
          AND YEAR(data_pedido) = YEAR(CURDATE()) AND MONTH(data_pedido) = MONTH(CURDATE())
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_one(&state.db)
    .await?;

    let now = Local::now();
    let days_passed = now.day().max(1) as f64;
    let total_days = days_in_month(now.year(), now.month()) as f64;
    let ticket_medio_cents = if month.qtd > 0 {
        month.total_cents / month.qtd
    } else {
        0
    };
    let projecao_cents = ((month.total_cents as f64 / days_passed) * total_days).round() as i64;

    // 12-month sales evolution
    let evolution = sqlx::query_as::<_, MonthlyPoint>(
        r#"
        SELECT DATE_FORMAT(data_pedido, '%m/%Y') AS mes_ano,
               CAST(IFNULL(SUM(total), 0) AS SIGNED) AS total_cents,
               COUNT(*) AS qtd
        FROM deliv_pedidos
        WHERE cliente_id = ? AND status != 5
          AND data_pedido >= DATE_SUB(NOW(), INTERVAL 12 MONTH)
        GROUP BY DATE_FORMAT(data_pedido, '%Y-%m'), DATE_FORMAT(data_pedido, '%m/%Y')
        ORDER BY DATE_FORMAT(data_pedido, '%Y-%m') ASC
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    // Neighborhood ranking filtered by period (day | week | month | year | total)
    let period_sql = match periodo.as_str() {
        "day" => "AND DATE(dp.data_pedido) = CURDATE()",
        "week" => "AND dp.data_pedido >= DATE_SUB(NOW(), INTERVAL 7 DAY)",
        "year" => "AND YEAR(dp.data_pedido) = YEAR(CURDATE())",
        "total" => "",
        _ => "AND YEAR(dp.data_pedido) = YEAR(CURDATE()) AND MONTH(dp.data_pedido) = MONTH(CURDATE())",
    };

    let bairros_sql = format!(
        r#"
        SELECT MAX(db.id) AS bairro_id,
               TRIM(IFNULL(NULLIF(du.bairro, ''), 'Sem bairro')) AS bairro,
               CAST(IFNULL(SUM(dp.total), 0) AS SIGNED) AS total_cents,
               COUNT(dp.pedido_num) AS qtd,
               MAX(db.lat) AS lat,
               MAX(db.lng) AS lng
        FROM deliv_pedidos AS dp
        JOIN deliv_user AS du ON du.id = dp.user_id
        LEFT JOIN deliv_bairros AS db ON TRIM(LOWER(db.bairro)) = TRIM(LOWER(du.bairro))
        WHERE dp.cliente_id = ? AND dp.status != 5 {period_sql}
        GROUP BY TRIM(IFNULL(NULLIF(du.bairro, ''), 'Sem bairro'))
        ORDER BY total_cents DESC
        LIMIT 30
        "#
    );

    let bairros = sqlx::query_as::<_, NeighborhoodRank>(&bairros_sql)
        .bind(claims.cliente_id)
        .fetch_all(&state.db)
        .await?;

    let city_state = sqlx::query_as::<_, CityStateRow>(
        "SELECT cidade, estado FROM deliv_cliente WHERE id = ? LIMIT 1",
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .unwrap_or(CityStateRow {
        cidade: Some("Fortaleza".into()),
        estado: Some("CE".into()),
    });

    Ok(Json(DashboardDto {
        periodo,
        updated_at: now.format("%d/%m/%Y %H:%M").to_string(),
        store_city: city_state.cidade.unwrap_or_else(|| "Fortaleza".into()),
        store_state: city_state.estado.unwrap_or_else(|| "CE".into()),
        summary: DashboardSummary {
            today: SummaryPeriod {
                total_cents: today.total_cents,
                qtd: today.qtd,
            },
            month: SummaryPeriod {
                total_cents: month.total_cents,
                qtd: month.qtd,
            },
            ticket_medio_cents,
            projecao_cents,
        },
        evolution,
        bairros,
    }))
}

#[derive(Deserialize)]
struct CoordsPayload {
    lat: String,
    lng: String,
}

async fn save_bairro_coords(
    State(state): State<AppState>,
    _claims: Claims,
    Path(id): Path<i32>,
    Json(p): Json<CoordsPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query("UPDATE deliv_bairros SET lat = ?, lng = ? WHERE id = ?")
        .bind(&p.lat)
        .bind(&p.lng)
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct LogisticsQuery {
    inicio: Option<String>,
    fim: Option<String>,
}

#[derive(FromRow, Serialize)]
struct DriverSummary {
    entregador_id: i32,
    driver_name: String,
    rides_count: i64,
    total_corridas_cents: i64,
    pendente_cents: i64,
}

#[derive(FromRow)]
struct RideRow {
    pedido_num: i32,
    pedido_sequencial: i32,
    data_pedido: NaiveDateTime,
    driver_name: String,
    customer_name: String,
    valor_corrida: i32,
    pago_entregador: i32,
    status_descr: String,
}

#[derive(Serialize)]
struct RideDto {
    pedido_num: i32,
    pedido_sequencial: i32,
    data_pedido: String,
    driver_name: String,
    customer_name: String,
    valor_corrida_cents: i32,
    pago_entregador: bool,
    status_descr: String,
}

#[derive(Serialize)]
struct LogisticsDto {
    by_driver: Vec<DriverSummary>,
    rides: Vec<RideDto>,
}

async fn logistics_summary(
    State(state): State<AppState>,
    claims: Claims,
    Query(q): Query<LogisticsQuery>,
) -> ApiResult<Json<LogisticsDto>> {
    let inicio = q
        .inicio
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "2000-01-01".into());
    let fim = q
        .fim
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "2099-12-31".into());

    let by_driver = sqlx::query_as::<_, DriverSummary>(
        r#"
        SELECT dp.entregador_id,
               de.nome AS driver_name,
               COUNT(*) AS rides_count,
               CAST(IFNULL(SUM(dp.valor_corrida), 0) AS SIGNED) AS total_corridas_cents,
               CAST(IFNULL(SUM(CASE WHEN dp.pago_entregador = 0 THEN dp.valor_corrida ELSE 0 END), 0) AS SIGNED) AS pendente_cents
        FROM deliv_pedidos AS dp
        JOIN deliv_entregadores AS de ON de.id = dp.entregador_id
        WHERE dp.cliente_id = ?
          AND dp.entregador_id IS NOT NULL
          AND DATE(dp.data_pedido) BETWEEN ? AND ?
        GROUP BY dp.entregador_id, de.nome
        ORDER BY rides_count DESC
        "#,
    )
    .bind(claims.cliente_id)
    .bind(&inicio)
    .bind(&fim)
    .fetch_all(&state.db)
    .await?;

    let ride_rows = sqlx::query_as::<_, RideRow>(
        r#"
        SELECT dp.pedido_num, dp.pedido_sequencial, dp.data_pedido,
               de.nome AS driver_name,
               du.nome AS customer_name,
               CAST(dp.valor_corrida AS SIGNED) AS valor_corrida,
               CAST(dp.pago_entregador AS SIGNED) AS pago_entregador,
               ds.status_descr
        FROM deliv_pedidos AS dp
        JOIN deliv_entregadores AS de ON de.id = dp.entregador_id
        JOIN deliv_user AS du ON du.id = dp.user_id
        JOIN deliv_status AS ds ON ds.id = dp.status
        WHERE dp.cliente_id = ?
          AND dp.entregador_id IS NOT NULL
          AND DATE(dp.data_pedido) BETWEEN ? AND ?
        ORDER BY dp.data_pedido DESC
        LIMIT 100
        "#,
    )
    .bind(claims.cliente_id)
    .bind(&inicio)
    .bind(&fim)
    .fetch_all(&state.db)
    .await?;

    let rides = ride_rows
        .into_iter()
        .map(|r| RideDto {
            pedido_num: r.pedido_num,
            pedido_sequencial: r.pedido_sequencial,
            data_pedido: r.data_pedido.format("%d/%m/%Y %H:%M").to_string(),
            driver_name: r.driver_name,
            customer_name: r.customer_name,
            valor_corrida_cents: r.valor_corrida,
            pago_entregador: r.pago_entregador == 1,
            status_descr: r.status_descr,
        })
        .collect();

    Ok(Json(LogisticsDto { by_driver, rides }))
}

#[derive(Deserialize)]
struct AssignLogisticsPayload {
    entregador_id: i32,
    valor_corrida_cents: i32,
}

async fn assign_logistics(
    State(state): State<AppState>,
    claims: Claims,
    Path(pedido_num): Path<i32>,
    Json(payload): Json<AssignLogisticsPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let res = sqlx::query(
        "UPDATE deliv_pedidos SET entregador_id = ?, valor_corrida = ? WHERE pedido_num = ? AND cliente_id = ?",
    )
    .bind(payload.entregador_id)
    .bind(payload.valor_corrida_cents)
    .bind(pedido_num)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Pedido não encontrado".into()));
    }

    // Marca automaticamente o motoboy como TRABALHOU na escala do dia (sem sobrescrever marcação manual)
    let _ = sqlx::query(
        "INSERT IGNORE INTO deliv_entregadores_escala (cliente_id, entregador_id, data_escala, status, diaria_cents, hora_extra_cents, obs) VALUES (?, ?, CURDATE(), 'TRABALHOU', 0, 0, NULL)",
    )
    .bind(claims.cliente_id)
    .bind(payload.entregador_id)
    .execute(&state.db)
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct MarkPaidPayload {
    pago: bool,
}

async fn mark_ride_paid(
    State(state): State<AppState>,
    claims: Claims,
    Path(pedido_num): Path<i32>,
    Json(payload): Json<MarkPaidPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query(
        "UPDATE deliv_pedidos SET pago_entregador = ? WHERE pedido_num = ? AND cliente_id = ?",
    )
    .bind(if payload.pago { 1 } else { 0 })
    .bind(pedido_num)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct ScheduleQuery {
    inicio: String,
    fim: String,
}

#[derive(FromRow, Serialize)]
struct ScheduleDriverRow {
    id: i32,
    nome: String,
    veiculo: Option<String>,
    placa: Option<String>,
    status: String,
}

#[derive(FromRow, Serialize)]
struct ScheduleEntryRow {
    entregador_id: i32,
    data_escala: String,
    status: String,
    diaria_cents: i32,
    hora_extra_cents: i32,
    obs: Option<String>,
}

#[derive(FromRow, Serialize)]
struct RideDayRow {
    entregador_id: i32,
    dia: String,
    rides_count: i64,
    total_corridas_cents: i64,
}

#[derive(Serialize)]
struct LogisticsScheduleDto {
    drivers: Vec<ScheduleDriverRow>,
    entries: Vec<ScheduleEntryRow>,
    ride_days: Vec<RideDayRow>,
}

async fn logistics_schedule(
    State(state): State<AppState>,
    claims: Claims,
    Query(q): Query<ScheduleQuery>,
) -> ApiResult<Json<LogisticsScheduleDto>> {
    let drivers = sqlx::query_as::<_, ScheduleDriverRow>(
        r#"
        SELECT id, nome, veiculo, placa, status
        FROM deliv_entregadores
        WHERE cliente_id = ?
        ORDER BY nome ASC
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    let entries = sqlx::query_as::<_, ScheduleEntryRow>(
        r#"
        SELECT entregador_id,
               DATE_FORMAT(data_escala, '%Y-%m-%d') AS data_escala,
               status,
               diaria_cents,
               hora_extra_cents,
               obs
        FROM deliv_entregadores_escala
        WHERE cliente_id = ?
          AND data_escala BETWEEN ? AND ?
        ORDER BY data_escala ASC
        "#,
    )
    .bind(claims.cliente_id)
    .bind(&q.inicio)
    .bind(&q.fim)
    .fetch_all(&state.db)
    .await?;

    let ride_days = sqlx::query_as::<_, RideDayRow>(
        r#"
        SELECT entregador_id,
               DATE_FORMAT(DATE(data_pedido), '%Y-%m-%d') AS dia,
               COUNT(*) AS rides_count,
               CAST(IFNULL(SUM(valor_corrida), 0) AS SIGNED) AS total_corridas_cents
        FROM deliv_pedidos
        WHERE cliente_id = ?
          AND entregador_id IS NOT NULL
          AND DATE(data_pedido) BETWEEN ? AND ?
        GROUP BY entregador_id, DATE(data_pedido)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(&q.inicio)
    .bind(&q.fim)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(LogisticsScheduleDto {
        drivers,
        entries,
        ride_days,
    }))
}

#[derive(Deserialize)]
struct UpsertSchedulePayload {
    entregador_id: i32,
    data_escala: String,
    status: String,
    diaria_cents: Option<i32>,
    hora_extra_cents: Option<i32>,
    obs: Option<String>,
}

async fn upsert_logistics_schedule(
    State(state): State<AppState>,
    claims: Claims,
    Json(payload): Json<UpsertSchedulePayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let st = payload.status.trim().to_uppercase();
    if st.is_empty() || st == "LIMPAR" {
        sqlx::query(
            "DELETE FROM deliv_entregadores_escala WHERE cliente_id = ? AND entregador_id = ? AND data_escala = ?",
        )
        .bind(claims.cliente_id)
        .bind(payload.entregador_id)
        .bind(&payload.data_escala)
        .execute(&state.db)
        .await?;
        return Ok(Json(serde_json::json!({ "ok": true, "deleted": true })));
    }

    let allowed = ["TRABALHOU", "HORA_EXTRA", "ESCALADO", "FOLGA", "FALTA"];
    if !allowed.contains(&st.as_str()) {
        return Err(AppError::BadRequest(
            "Status inválido. Use TRABALHOU, HORA_EXTRA, ESCALADO, FOLGA ou FALTA.".into(),
        ));
    }

    let diaria = payload.diaria_cents.unwrap_or(0).max(0);
    let hora_extra = payload.hora_extra_cents.unwrap_or(0).max(0);
    let obs = payload
        .obs
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    sqlx::query(
        r#"
        INSERT INTO deliv_entregadores_escala (cliente_id, entregador_id, data_escala, status, diaria_cents, hora_extra_cents, obs)
        VALUES (?, ?, ?, ?, ?, ?, ?)
        ON DUPLICATE KEY UPDATE
            status = VALUES(status),
            diaria_cents = VALUES(diaria_cents),
            hora_extra_cents = VALUES(hora_extra_cents),
            obs = VALUES(obs)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(payload.entregador_id)
    .bind(&payload.data_escala)
    .bind(&st)
    .bind(diaria)
    .bind(hora_extra)
    .bind(&obs)
    .execute(&state.db)
    .await?;

    Ok(Json(serde_json::json!({ "ok": true })))
}
