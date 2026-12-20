use std::collections::{BTreeMap, HashMap};

use axum::{
    extract::{Path, Query, State},
    routing::{delete, get, post, put},
    Json, Router,
};
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::FromRow;

use crate::{auth::Claims, error::ApiResult, state::AppState};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/reports/sales", get(sales_report))
        .route("/reports/last-sales", get(last_sales_report))
        .route(
            "/reports/customers",
            get(customers_report).post(create_customer),
        )
        .route("/reports/customers/{id}", put(update_customer))
        .route("/settings", get(get_settings))
        .route("/settings/theme", put(save_theme))
        .route("/settings/hours", put(save_hours))
        .route("/settings/delivery", put(save_delivery))
        .route("/settings/freight", put(save_freight))
        .route("/settings/areas", post(create_delivery_area))
        .route("/settings/areas/{id}", delete(delete_delivery_area))
        .route("/settings/neighborhoods", post(create_neighborhood))
        .route("/settings/neighborhoods/{id}", delete(delete_neighborhood))
        .route("/settings/neighborhood-fees", put(save_neighborhood_fees))
        .route("/settings/payments", put(save_payments))
        .route("/settings/printer", put(save_printer))
        .route(
            "/settings/receipt-layout",
            get(get_receipt_layout).put(save_receipt_layout),
        )
        .route("/settings/ifood", put(save_ifood))
        // Fidelidade (Pontos)
        .route("/loyalty", get(get_loyalty_admin).put(save_loyalty_config))
        .route("/loyalty/adjust", post(adjust_loyalty_points))
        // Impressoras por Setor / Categoria
        .route("/printers", get(list_sector_printers).post(create_sector_printer))
        .route(
            "/printers/{id}",
            put(update_sector_printer).delete(delete_sector_printer),
        )
        // QZ Tray — Certificado digital e assinatura SHA256
        .route("/qz/cert", get(qz_get_cert))
        .route("/qz/sign", post(qz_sign_request))
}

// ---------------- RELATÓRIOS ----------------
#[derive(Deserialize)]
struct SalesReportQuery {
    inicio: Option<String>,
    fim: Option<String>,
    status: Option<i32>,
    pedido: Option<i32>,
    pagamento: Option<String>,
    categoria_id: Option<i32>,
}

#[derive(FromRow)]
struct SalesRow {
    pedido_num: i32,
    pedido_sequencial: i32,
    data_pedido: NaiveDateTime,
    customer_name: String,
    customer_phone: Option<String>,
    user_endereco: Option<String>,
    user_rua: Option<String>,
    user_numero: Option<String>,
    user_bairro: Option<String>,
    dados_entrega: Option<String>,
    meio_pagamento: String,
    tipo_entrega: String,
    cupom: Option<String>,
    troco: Option<String>,
    rastreio: Option<String>,
    pedido: Option<String>,
    total: i32,
    frete: i32,
    desconto: i32,
    status: i32,
    status_descr: String,
}

#[derive(Serialize)]
struct SalesItemDto {
    pedido_num: i32,
    pedido_sequencial: i32,
    data_pedido: String,
    data_iso: String,
    customer_name: String,
    customer_phone: String,
    endereco: String,
    bairro: String,
    complemento: String,
    meio_pagamento: String,
    tipo_entrega: String,
    cupom: String,
    troco: String,
    rastreio: String,
    subtotal_cents: i32,
    frete_cents: i32,
    desconto_cents: i32,
    total_cents: i32,
    status: i32,
    status_descr: String,
    items: Value,
}

#[derive(Serialize)]
struct PaymentBreakdownDto {
    meio_pagamento: String,
    count: usize,
    total_cents: i64,
}

#[derive(Serialize)]
struct DaySeriesDto {
    date: String,
    label: String,
    count: usize,
    total_cents: i64,
}

#[derive(Serialize)]
struct NeighborhoodSeriesDto {
    bairro: String,
    count: usize,
    total_cents: i64,
}

#[derive(Serialize)]
struct CategorySalesDto {
    cat_id: i32,
    cat_descr: String,
    qtd_itens: i64,
    total_cents: i64,
}

#[derive(Serialize)]
struct ProductSalesDto {
    prd_id: i32,
    prd_descr: String,
    cat_descr: String,
    qtd: i64,
    total_cents: i64,
}

#[derive(Serialize)]
struct SalesReportDto {
    products_cents: i64,
    frete_cents: i64,
    desconto_cents: i64,
    total_cents: i64,
    avg_ticket_cents: i64,
    count: usize,
    valid_count: usize,
    canceled_count: usize,
    by_payment: Vec<PaymentBreakdownDto>,
    by_day: Vec<DaySeriesDto>,
    by_neighborhood: Vec<NeighborhoodSeriesDto>,
    by_category: Vec<CategorySalesDto>,
    by_product: Vec<ProductSalesDto>,
    items: Vec<SalesItemDto>,
}

fn extract_delivery_address(
    dados_entrega: Option<&str>,
    user_endereco: Option<&str>,
    user_rua: Option<&str>,
    user_numero: Option<&str>,
    user_bairro: Option<&str>,
) -> (String, String, String) {
    let parsed: Option<Value> = dados_entrega.and_then(|s| serde_json::from_str(s).ok());
    let str_field = |keys: &[&str]| -> String {
        if let Some(ref v) = parsed {
            for k in keys {
                if let Some(s) = v.get(*k).and_then(|x| x.as_str()) {
                    if !s.trim().is_empty() {
                        return s.trim().to_string();
                    }
                }
            }
        }
        String::new()
    };

    let mut rua = str_field(&["endereco", "lgr", "rua"]);
    if rua.is_empty() {
        rua = user_rua
            .filter(|s| !s.trim().is_empty())
            .or(user_endereco)
            .unwrap_or("")
            .trim()
            .to_string();
    }
    let mut num = str_field(&["numero", "num"]);
    if num.is_empty() {
        num = user_numero.unwrap_or("").trim().to_string();
    }
    let mut bairro = str_field(&["bairro"]);
    if bairro.is_empty() {
        bairro = user_bairro.unwrap_or("").trim().to_string();
    }
    let complemento = str_field(&["complemento", "comp"]);

    let endereco = if !rua.is_empty() && !num.is_empty() {
        format!("{}, {}", rua, num)
    } else if !rua.is_empty() {
        rua
    } else {
        String::new()
    };

    (endereco, bairro, complemento)
}

async fn sales_report(
    State(state): State<AppState>,
    claims: Claims,
    Query(q): Query<SalesReportQuery>,
) -> ApiResult<Json<SalesReportDto>> {
    let inicio = q
        .inicio
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "2000-01-01".into());
    let fim = q
        .fim
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "2099-12-31".into());

    let rows = sqlx::query_as::<_, SalesRow>(
        r#"
        SELECT dp.pedido_num,
               dp.pedido_sequencial,
               dp.data_pedido,
               du.nome AS customer_name,
               du.celular AS customer_phone,
               du.endereco AS user_endereco,
               du.rua AS user_rua,
               du.numero AS user_numero,
               du.bairro AS user_bairro,
               dp.dados_entrega,
               dp.meio_pagamento,
               dp.tipo_entrega,
               dp.cupom,
               dp.troco,
               dp.rastreio,
               dp.pedido,
               CAST(dp.total AS SIGNED) AS total,
               CAST(dp.frete AS SIGNED) AS frete,
               CAST(COALESCE(dp.desconto, 0) AS SIGNED) AS desconto,
               dp.status,
               ds.status_descr
        FROM deliv_pedidos AS dp
        JOIN deliv_user AS du ON du.id = dp.user_id
        JOIN deliv_status AS ds ON ds.id = dp.status
        WHERE dp.cliente_id = ? AND DATE(dp.data_pedido) BETWEEN ? AND ?
        ORDER BY dp.data_pedido DESC, dp.pedido_num DESC
        "#,
    )
    .bind(claims.cliente_id)
    .bind(&inicio)
    .bind(&fim)
    .fetch_all(&state.db)
    .await?;

    let status_filter = q.status.filter(|&s| s > 0);
    let pedido_filter = q.pedido.filter(|&p| p > 0);
    let cat_filter = q.categoria_id.filter(|&c| c > 0);
    let pag_filter = q
        .pagamento
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty() && s != "all");

    // Mapa prd_id -> (cat_id, cat_descr) para agregação por categoria/produto
    let prod_cats: Vec<(i32, i32, String)> = sqlx::query_as(
        r#"
        SELECT p.prd_id,
               CAST(COALESCE(p.prd_categoria, 0) AS SIGNED),
               COALESCE(c.cat_descr, 'Outros')
        FROM deliv_produtos AS p
        LEFT JOIN deliv_categorias AS c ON c.cat_id = p.prd_categoria
        WHERE p.cliente_id = ?
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let mut prd_cat_map: HashMap<i32, (i32, String)> = HashMap::new();
    for (pid, cid, cname) in prod_cats {
        prd_cat_map.insert(pid, (cid, cname));
    }

    let filtered: Vec<SalesRow> = rows
        .into_iter()
        .filter(|r| {
            if let Some(st) = status_filter {
                if r.status != st {
                    return false;
                }
            }
            if let Some(pnum) = pedido_filter {
                if r.pedido_num != pnum && r.pedido_sequencial != pnum {
                    return false;
                }
            }
            if let Some(ref pf) = pag_filter {
                if !r.meio_pagamento.to_lowercase().contains(pf) {
                    return false;
                }
            }
            if let Some(target_cat) = cat_filter {
                let parsed: Vec<Value> = r
                    .pedido
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<Vec<Value>>(s).ok())
                    .unwrap_or_default();
                let has_cat = parsed.iter().any(|it| {
                    let pid = it.get("prd_id").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    let item_cat = it
                        .get("cat_id")
                        .and_then(|v| v.as_i64())
                        .map(|v| v as i32)
                        .or_else(|| prd_cat_map.get(&pid).map(|(c, _)| *c))
                        .unwrap_or(0);
                    item_cat == target_cat
                });
                if !has_cat {
                    return false;
                }
            }
            true
        })
        .collect();

    let mut products_cents: i64 = 0;
    let mut frete_cents: i64 = 0;
    let mut desconto_cents: i64 = 0;
    let mut valid_count: usize = 0;
    let mut canceled_count: usize = 0;

    let mut pay_map: HashMap<String, (usize, i64)> = HashMap::new();
    let mut day_map: BTreeMap<String, (String, usize, i64)> = BTreeMap::new();
    let mut bairro_map: HashMap<String, (usize, i64)> = HashMap::new();
    let mut cat_sales_map: HashMap<i32, (String, i64, i64)> = HashMap::new();
    let mut prod_sales_map: HashMap<(i32, String), (String, i64, i64)> = HashMap::new();

    let mut items = Vec::with_capacity(filtered.len());

    for r in filtered {
        let (endereco, bairro, complemento) = extract_delivery_address(
            r.dados_entrega.as_deref(),
            r.user_endereco.as_deref(),
            r.user_rua.as_deref(),
            r.user_numero.as_deref(),
            r.user_bairro.as_deref(),
        );
        let grand = (r.total + r.frete) as i64;
        let is_canceled = r.status == 5;

        let parsed_items: Value = r
            .pedido
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_else(|| serde_json::json!([]));

        if is_canceled {
            canceled_count += 1;
        } else {
            valid_count += 1;
            products_cents += r.total as i64;
            frete_cents += r.frete as i64;
            desconto_cents += r.desconto as i64;

            let pay_key = if r.meio_pagamento.trim().is_empty() {
                "Outros".to_string()
            } else {
                r.meio_pagamento.trim().to_string()
            };
            let pe = pay_map.entry(pay_key).or_insert((0, 0));
            pe.0 += 1;
            pe.1 += grand;

            let day_key = r.data_pedido.format("%Y-%m-%d").to_string();
            let day_label = r.data_pedido.format("%d/%m").to_string();
            let de = day_map.entry(day_key).or_insert((day_label, 0, 0));
            de.1 += 1;
            de.2 += grand;

            let b_key = if bairro.is_empty() {
                "Retirada / Sem bairro".to_string()
            } else {
                bairro.clone()
            };
            let be = bairro_map.entry(b_key).or_insert((0, 0));
            be.0 += 1;
            be.1 += grand;

            if let Some(arr) = parsed_items.as_array() {
                for it in arr {
                    let pid = it.get("prd_id").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    let qtd = it.get("prd_qtd").and_then(|v| v.as_i64()).unwrap_or(1).max(1);
                    let unit_val = it.get("prd_valor").and_then(|v| v.as_i64()).unwrap_or(0);
                    let adc_sum: i64 = it
                        .get("adicionais")
                        .and_then(|v| v.as_array())
                        .map(|adcs| {
                            adcs.iter()
                                .map(|a| {
                                    let av = a.get("adc_valor").and_then(|x| x.as_i64()).unwrap_or(0);
                                    let aq = a.get("adc_qtd").and_then(|x| x.as_i64()).unwrap_or(1);
                                    av * aq
                                })
                                .sum()
                        })
                        .unwrap_or(0);
                    let line_total = (unit_val + adc_sum) * qtd;
                    let descr = it
                        .get("prd_descr")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Produto")
                        .trim()
                        .to_string();

                    let (cid, cname) = if pid < 0 {
                        (-1, "Combos".to_string())
                    } else if let Some((c, n)) = prd_cat_map.get(&pid) {
                        (*c, n.clone())
                    } else {
                        (0, "Outros".to_string())
                    };

                    if let Some(target_cat) = cat_filter {
                        if cid != target_cat {
                            continue;
                        }
                    }

                    let ce = cat_sales_map.entry(cid).or_insert((cname.clone(), 0, 0));
                    ce.1 += qtd;
                    ce.2 += line_total;

                    let prd_e = prod_sales_map
                        .entry((pid, descr))
                        .or_insert((cname, 0, 0));
                    prd_e.1 += qtd;
                    prd_e.2 += line_total;
                }
            }
        }

        items.push(SalesItemDto {
            pedido_num: r.pedido_num,
            pedido_sequencial: r.pedido_sequencial,
            data_pedido: r.data_pedido.format("%d/%m/%Y %H:%M").to_string(),
            data_iso: r.data_pedido.format("%Y-%m-%dT%H:%M:%S").to_string(),
            customer_name: r.customer_name,
            customer_phone: r.customer_phone.unwrap_or_default(),
            endereco,
            bairro,
            complemento,
            meio_pagamento: r.meio_pagamento,
            tipo_entrega: r.tipo_entrega,
            cupom: r.cupom.unwrap_or_default(),
            troco: r.troco.unwrap_or_default(),
            rastreio: r.rastreio.unwrap_or_default(),
            subtotal_cents: r.total,
            frete_cents: r.frete,
            desconto_cents: r.desconto,
            total_cents: r.total + r.frete,
            status: r.status,
            status_descr: r.status_descr,
            items: parsed_items,
        });
    }

    let total_cents = products_cents + frete_cents;
    let avg_ticket_cents = if valid_count > 0 {
        total_cents / (valid_count as i64)
    } else {
        0
    };

    let mut by_payment: Vec<PaymentBreakdownDto> = pay_map
        .into_iter()
        .map(|(meio_pagamento, (count, total_cents))| PaymentBreakdownDto {
            meio_pagamento,
            count,
            total_cents,
        })
        .collect();
    by_payment.sort_by(|a, b| b.total_cents.cmp(&a.total_cents));

    let by_day: Vec<DaySeriesDto> = day_map
        .into_iter()
        .map(|(date, (label, count, total_cents))| DaySeriesDto {
            date,
            label,
            count,
            total_cents,
        })
        .collect();

    let mut by_neighborhood: Vec<NeighborhoodSeriesDto> = bairro_map
        .into_iter()
        .map(|(bairro, (count, total_cents))| NeighborhoodSeriesDto {
            bairro,
            count,
            total_cents,
        })
        .collect();
    by_neighborhood.sort_by(|a, b| b.total_cents.cmp(&a.total_cents));
    by_neighborhood.truncate(6);

    let mut by_category: Vec<CategorySalesDto> = cat_sales_map
        .into_iter()
        .map(|(cat_id, (cat_descr, qtd_itens, total_cents))| CategorySalesDto {
            cat_id,
            cat_descr,
            qtd_itens,
            total_cents,
        })
        .collect();
    by_category.sort_by(|a, b| b.total_cents.cmp(&a.total_cents));

    let mut by_product: Vec<ProductSalesDto> = prod_sales_map
        .into_iter()
        .map(|((prd_id, prd_descr), (cat_descr, qtd, total_cents))| ProductSalesDto {
            prd_id,
            prd_descr,
            cat_descr,
            qtd,
            total_cents,
        })
        .collect();
    by_product.sort_by(|a, b| b.total_cents.cmp(&a.total_cents));
    by_product.truncate(30);

    let count = items.len();

    Ok(Json(SalesReportDto {
        products_cents,
        frete_cents,
        desconto_cents,
        total_cents,
        avg_ticket_cents,
        count,
        valid_count,
        canceled_count,
        by_payment,
        by_day,
        by_neighborhood,
        by_category,
        by_product,
        items,
    }))
}

#[derive(Deserialize)]
struct LastSalesQuery {
    nome: Option<String>,
    desde: Option<String>,
}

#[derive(FromRow)]
struct LastSaleRow {
    id: i32,
    nome: String,
    celular: String,
    bairro: Option<String>,
    ultima_compra: NaiveDateTime,
    total_pedidos: i64,
    total_gasto_cents: i64,
    ultimo_pedido_num: i32,
    ultimo_pedido_seq: i32,
    ultimo_valor_cents: i32,
    ultimo_rastreio: Option<String>,
    ultimo_pedido_json: Option<String>,
}

#[derive(Serialize)]
struct LastSaleDto {
    id: i32,
    nome: String,
    celular: String,
    bairro: String,
    ultima_compra: String,
    ultima_compra_iso: String,
    dias_sem_comprar: i64,
    total_pedidos: i64,
    total_gasto_cents: i64,
    ultimo_pedido_num: i32,
    ultimo_pedido_seq: i32,
    ultimo_valor_cents: i32,
    ultimo_rastreio: String,
    ultimo_items: Value,
}

async fn last_sales_report(
    State(state): State<AppState>,
    claims: Claims,
    Query(q): Query<LastSalesQuery>,
) -> ApiResult<Json<Vec<LastSaleDto>>> {
    let desde = q
        .desde
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "2000-01-01".into());
    let nome_like = format!("%{}%", q.nome.unwrap_or_default().trim());

    let rows = sqlx::query_as::<_, LastSaleRow>(
        r#"
        SELECT du.id,
               du.nome,
               du.celular,
               du.bairro,
               agg.ultima_compra,
               agg.total_pedidos,
               agg.total_gasto_cents,
               last_p.pedido_num AS ultimo_pedido_num,
               last_p.pedido_sequencial AS ultimo_pedido_seq,
               CAST(last_p.total AS SIGNED) AS ultimo_valor_cents,
               last_p.rastreio AS ultimo_rastreio,
               last_p.pedido AS ultimo_pedido_json
        FROM (
            SELECT user_id,
                   MAX(data_pedido) AS ultima_compra,
                   MAX(pedido_num) AS max_pedido_num,
                   COUNT(pedido_num) AS total_pedidos,
                   CAST(IFNULL(SUM(total), 0) AS SIGNED) AS total_gasto_cents
            FROM deliv_pedidos
            WHERE cliente_id = ? AND status != 5 AND DATE(data_pedido) >= ?
            GROUP BY user_id
        ) AS agg
        JOIN deliv_user AS du ON du.id = agg.user_id
        JOIN deliv_pedidos AS last_p ON last_p.pedido_num = agg.max_pedido_num
        WHERE du.nome LIKE ?
        ORDER BY agg.ultima_compra DESC
        LIMIT 300
        "#,
    )
    .bind(claims.cliente_id)
    .bind(&desde)
    .bind(&nome_like)
    .fetch_all(&state.db)
    .await?;

    let today = chrono::Local::now().date_naive();

    Ok(Json(
        rows.into_iter()
            .map(|r| {
                let days = (today - r.ultima_compra.date()).num_days().max(0);
                let ultimo_items: Value = r
                    .ultimo_pedido_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or_else(|| serde_json::json!([]));
                LastSaleDto {
                    id: r.id,
                    nome: r.nome,
                    celular: r.celular,
                    bairro: r.bairro.unwrap_or_default(),
                    ultima_compra: r.ultima_compra.format("%d/%m/%Y %H:%M").to_string(),
                    ultima_compra_iso: r.ultima_compra.format("%Y-%m-%dT%H:%M:%S").to_string(),
                    dias_sem_comprar: days,
                    total_pedidos: r.total_pedidos,
                    total_gasto_cents: r.total_gasto_cents,
                    ultimo_pedido_num: r.ultimo_pedido_num,
                    ultimo_pedido_seq: r.ultimo_pedido_seq,
                    ultimo_valor_cents: r.ultimo_valor_cents,
                    ultimo_rastreio: r.ultimo_rastreio.unwrap_or_default(),
                    ultimo_items,
                }
            })
            .collect(),
    ))
}

#[derive(FromRow)]
struct CustomerRow {
    id: i32,
    nome: String,
    celular: String,
    email: Option<String>,
    bairro: Option<String>,
    endereco: Option<String>,
    rua: Option<String>,
    numero: Option<String>,
    complemento: Option<String>,
    cep: Option<String>,
    cidade: Option<String>,
    estado: Option<String>,
    total_pedidos: i64,
    total_gasto_cents: i64,
    ultima_compra: Option<NaiveDateTime>,
    pontos_fidelidade: i32,
}

#[derive(Serialize)]
struct CustomerDto {
    id: i32,
    nome: String,
    celular: String,
    email: String,
    bairro: String,
    endereco: String,
    numero: String,
    complemento: String,
    cep: String,
    cidade: String,
    estado: String,
    total_pedidos: i64,
    total_gasto_cents: i64,
    ultima_compra: String,
    pontos_fidelidade: i32,
}

#[derive(Deserialize)]
struct CustomerPayload {
    nome: String,
    celular: String,
    email: Option<String>,
    cep: Option<String>,
    endereco: Option<String>,
    numero: Option<String>,
    complemento: Option<String>,
    bairro: Option<String>,
    cidade: Option<String>,
    estado: Option<String>,
}

async fn customers_report(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<CustomerDto>>> {
    ensure_loyalty_tables(&state.db).await;
    let rows = sqlx::query_as::<_, CustomerRow>(
        r#"
        SELECT u.id,
               u.nome,
               u.celular,
               u.email,
               u.bairro,
               u.endereco,
               u.rua,
               u.numero,
               u.complemento,
               u.cep,
               u.cidade,
               u.estado,
               COUNT(p.pedido_num) AS total_pedidos,
               CAST(IFNULL(SUM(p.total + p.frete), 0) AS SIGNED) AS total_gasto_cents,
               MAX(p.data_pedido) AS ultima_compra,
               CAST(COALESCE(fs.pontos, 0) AS SIGNED) AS pontos_fidelidade
        FROM deliv_user AS u
        LEFT JOIN deliv_pedidos AS p
          ON p.user_id = u.id AND p.cliente_id = u.cliente_id AND p.status != 5
        LEFT JOIN deliv_fidelidade_saldo AS fs
          ON fs.user_id = u.id AND fs.cliente_id = u.cliente_id
        WHERE u.cliente_id = ? AND COALESCE(u.isMesa, 0) = 0
        GROUP BY u.id, u.nome, u.celular, u.email, u.bairro, u.endereco, u.rua,
                 u.numero, u.complemento, u.cep, u.cidade, u.estado, fs.pontos
        ORDER BY total_gasto_cents DESC, u.nome ASC
        LIMIT 500
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(
        rows.into_iter()
            .map(|r| {
                let end = r
                    .endereco
                    .filter(|s| !s.trim().is_empty())
                    .or(r.rua)
                    .unwrap_or_default();
                CustomerDto {
                    id: r.id,
                    nome: r.nome,
                    celular: r.celular,
                    email: r.email.unwrap_or_default(),
                    bairro: r.bairro.unwrap_or_default(),
                    endereco: end,
                    numero: r.numero.unwrap_or_default(),
                    complemento: r.complemento.unwrap_or_default(),
                    cep: r.cep.unwrap_or_default(),
                    cidade: r.cidade.unwrap_or_else(|| "Fortaleza".into()),
                    estado: r.estado.unwrap_or_else(|| "CE".into()),
                    total_pedidos: r.total_pedidos,
                    total_gasto_cents: r.total_gasto_cents,
                    ultima_compra: r
                        .ultima_compra
                        .map(|d| d.format("%d/%m/%Y").to_string())
                        .unwrap_or_default(),
                    pontos_fidelidade: r.pontos_fidelidade,
                }
            })
            .collect(),
    ))
}

async fn create_customer(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<CustomerPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let nome = p.nome.trim();
    if nome.is_empty() {
        return Err(crate::error::AppError::BadRequest(
            "Nome do cliente obrigatório".into(),
        ));
    }
    let cel: String = p.celular.chars().filter(|c| c.is_ascii_digit()).collect();
    let end = p.endereco.unwrap_or_default().trim().to_string();
    let res = sqlx::query(
        r#"
        INSERT INTO deliv_user
            (cliente_id, nome, celular, email, cep, endereco, rua, numero, complemento, bairro, cidade, estado, isMesa)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(nome)
    .bind(&cel)
    .bind(p.email.unwrap_or_default().trim().to_string())
    .bind(p.cep.unwrap_or_default().trim().to_string())
    .bind(&end)
    .bind(&end)
    .bind(p.numero.unwrap_or_default().trim().to_string())
    .bind(p.complemento.unwrap_or_default().trim().to_string())
    .bind(p.bairro.unwrap_or_default().trim().to_string())
    .bind(
        p.cidade
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Fortaleza".into()),
    )
    .bind(
        p.estado
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "CE".into()),
    )
    .execute(&state.db)
    .await?;

    Ok(Json(serde_json::json!({ "ok": true, "id": res.last_insert_id() })))
}

async fn update_customer(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(p): Json<CustomerPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let nome = p.nome.trim();
    if nome.is_empty() {
        return Err(crate::error::AppError::BadRequest(
            "Nome do cliente obrigatório".into(),
        ));
    }
    let cel: String = p.celular.chars().filter(|c| c.is_ascii_digit()).collect();
    let end = p.endereco.unwrap_or_default().trim().to_string();

    let res = sqlx::query(
        r#"
        UPDATE deliv_user
        SET nome = ?, celular = ?, email = ?, cep = ?, endereco = ?, rua = ?,
            numero = ?, complemento = ?, bairro = ?, cidade = ?, estado = ?
        WHERE id = ? AND cliente_id = ? AND COALESCE(isMesa, 0) = 0
        "#,
    )
    .bind(nome)
    .bind(&cel)
    .bind(p.email.unwrap_or_default().trim().to_string())
    .bind(p.cep.unwrap_or_default().trim().to_string())
    .bind(&end)
    .bind(&end)
    .bind(p.numero.unwrap_or_default().trim().to_string())
    .bind(p.complemento.unwrap_or_default().trim().to_string())
    .bind(p.bairro.unwrap_or_default().trim().to_string())
    .bind(
        p.cidade
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Fortaleza".into()),
    )
    .bind(
        p.estado
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "CE".into()),
    )
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    if res.rows_affected() == 0 {
        return Err(crate::error::AppError::NotFound(
            "Cliente não encontrado".into(),
        ));
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

// ---------------- CONFIGURAÇÕES ----------------
#[derive(FromRow, Serialize)]
struct HoursDto {
    func_dias: String,
    func_hora: String,
}

#[derive(FromRow)]
struct DeliveryConfigRow {
    tempo_balcao: Option<String>,
    tempo_entrega: Option<String>,
    enable_balcao: i32,
    enable_entrega: i32,
    enable_uber: i32,
    enable_agendamento: i32,
    pedido_minimo_valor_cents: i32,
    pedido_minimo_qtd: i32,
    layout_moderno: i32,
    exibir_codigo_produto: i32,
    enable_picpay: i32,
    picpay: Option<String>,
    formas_pagamento: Option<String>,
    tipo_frete: Option<String>,
    taxa_fixa: i32,
    distancia: i32,
    valor_distancia: i32,
    frete_gratis_acima: i32,
}

#[derive(Serialize)]
struct DeliveryConfigDto {
    tempo_balcao: String,
    tempo_entrega: String,
    enable_balcao: i32,
    enable_entrega: i32,
    enable_uber: i32,
    enable_agendamento: i32,
    pedido_minimo_valor_cents: i32,
    pedido_minimo_qtd: i32,
    layout_moderno: i32,
    exibir_codigo_produto: i32,
    enable_picpay: i32,
    picpay: String,
    formas_pagamento: Value,
    tipo_frete: String,
    taxa_fixa_cents: i32,
    distancia: i32,
    valor_distancia: i32,
    frete_gratis_acima_cents: i32,
}

#[derive(FromRow, Serialize)]
struct NeighborhoodFeeDto {
    bairro_id: i32,
    bairro: String,
    valor_cents: i32,
}

#[derive(FromRow, Serialize, Deserialize)]
struct KmRangeDto {
    id: Option<i32>,
    km_min: f64,
    km_max: f64,
    valor_cents: i32,
    gratis_acima_cents: i32,
    status: i32,
}

#[derive(FromRow, Serialize)]
struct DeliveryAreaDto {
    id: i32,
    nome: String,
    tipo: String,
    coordenadas: Option<String>,
    raio: f64,
    valor_entrega: i32,
    status: i32,
}

#[derive(FromRow, Serialize)]
struct PaymentConfigDto {
    aceita_pix: i32,
    aceita_cartao: i32,
    aceita_dinheiro: i32,
    chave_pix: Option<String>,
    nome_beneficiario: Option<String>,
}

#[derive(FromRow, Serialize)]
struct IfoodConfigDto {
    ifood_merchant_id: Option<String>,
    ifood_connected: i32,
}

#[derive(Serialize)]
struct SettingsDto {
    hours: HoursDto,
    delivery: DeliveryConfigDto,
    neighborhoods: Vec<NeighborhoodFeeDto>,
    km_ranges: Vec<KmRangeDto>,
    areas: Vec<DeliveryAreaDto>,
    payments: PaymentConfigDto,
    printer: String,
    ifood: IfoodConfigDto,
}

async fn get_settings(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<SettingsDto>> {
    let hours = sqlx::query_as::<_, HoursDto>(
        "SELECT func_dias, func_hora FROM deliv_funcionamento WHERE func_cliente_id = ? LIMIT 1",
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .unwrap_or(HoursDto {
        func_dias: "1-1-1-1-1-1-1".into(),
        func_hora: "08:00-23:00.08:00-23:00.08:00-23:00.08:00-23:00.08:00-23:00.08:00-23:00.08:00-23:00".into(),
    });

    let drow = sqlx::query_as::<_, DeliveryConfigRow>(
        r#"
        SELECT tempo_balcao,
               tempo_entrega,
               CAST(COALESCE(enable_balcao, 1) AS SIGNED) AS enable_balcao,
               CAST(COALESCE(enable_entrega, 1) AS SIGNED) AS enable_entrega,
               CAST(COALESCE(enable_uber, 0) AS SIGNED) AS enable_uber,
               CAST(COALESCE(enable_agendamento, 0) AS SIGNED) AS enable_agendamento,
               CAST(ROUND(COALESCE(pedido_minimo_valor, 0) * 100) AS SIGNED) AS pedido_minimo_valor_cents,
               CAST(COALESCE(pedido_minimo_qtd, 0) AS SIGNED) AS pedido_minimo_qtd,
               CAST(COALESCE(layout_moderno, 0) AS SIGNED) AS layout_moderno,
               CAST(COALESCE(exibir_codigo_produto, 1) AS SIGNED) AS exibir_codigo_produto,
               CAST(COALESCE(enable_picpay, 0) AS SIGNED) AS enable_picpay,
               picpay,
               formas_pagamento,
               tipo_frete,
               CAST(COALESCE(taxa_fixa, 0) AS SIGNED) AS taxa_fixa,
               CAST(COALESCE(distancia, 10) AS SIGNED) AS distancia,
               CAST(COALESCE(valor_distancia, 600) AS SIGNED) AS valor_distancia,
               CAST(COALESCE(frete_gratis_acima, 0) AS SIGNED) AS frete_gratis_acima
        FROM deliv_dados_entrega
        WHERE de_cliente_id = ?
        LIMIT 1
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;

    let delivery = match drow {
        Some(r) => {
            let formas: Value = r
                .formas_pagamento
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_else(|| serde_json::json!({}));
            DeliveryConfigDto {
                tempo_balcao: r.tempo_balcao.unwrap_or_else(|| "15-25 min".into()),
                tempo_entrega: r.tempo_entrega.unwrap_or_else(|| "30-45 min".into()),
                enable_balcao: r.enable_balcao,
                enable_entrega: r.enable_entrega,
                enable_uber: r.enable_uber,
                enable_agendamento: r.enable_agendamento,
                pedido_minimo_valor_cents: r.pedido_minimo_valor_cents,
                pedido_minimo_qtd: r.pedido_minimo_qtd,
                layout_moderno: r.layout_moderno,
                exibir_codigo_produto: r.exibir_codigo_produto,
                enable_picpay: r.enable_picpay,
                picpay: r.picpay.unwrap_or_default(),
                formas_pagamento: formas,
                tipo_frete: r.tipo_frete.unwrap_or_else(|| "bairro".into()),
                taxa_fixa_cents: r.taxa_fixa,
                distancia: r.distancia,
                valor_distancia: r.valor_distancia,
                frete_gratis_acima_cents: r.frete_gratis_acima,
            }
        }
        None => DeliveryConfigDto {
            tempo_balcao: "15-25 min".into(),
            tempo_entrega: "30-45 min".into(),
            enable_balcao: 1,
            enable_entrega: 1,
            enable_uber: 0,
            enable_agendamento: 0,
            pedido_minimo_valor_cents: 0,
            pedido_minimo_qtd: 0,
            layout_moderno: 0,
            exibir_codigo_produto: 1,
            enable_picpay: 0,
            picpay: String::new(),
            formas_pagamento: serde_json::json!({}),
            tipo_frete: "bairro".into(),
            taxa_fixa_cents: 0,
            distancia: 10,
            valor_distancia: 600,
            frete_gratis_acima_cents: 0,
        },
    };

    let neighborhoods = sqlx::query_as::<_, NeighborhoodFeeDto>(
        r#"
        SELECT db.id AS bairro_id, db.bairro, CAST(IFNULL(de.valor, 0) AS SIGNED) AS valor_cents
        FROM deliv_bairros AS db
        LEFT JOIN deliv_entrega_bairro AS de ON de.bairro_id = db.id AND de.cliente_id = ?
        ORDER BY db.bairro ASC
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    let km_ranges = sqlx::query_as::<_, KmRangeDto>(
        r#"
        SELECT id,
               CAST(km_min AS DOUBLE) AS km_min,
               CAST(km_max AS DOUBLE) AS km_max,
               CAST(valor AS SIGNED) AS valor_cents,
               CAST(COALESCE(gratis_acima, 0) AS SIGNED) AS gratis_acima_cents,
               CAST(COALESCE(status, 1) AS SIGNED) AS status
        FROM deliv_frete_faixas
        WHERE cliente_id = ?
        ORDER BY km_min ASC
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    let areas = sqlx::query_as::<_, DeliveryAreaDto>(
        r#"
        SELECT id, nome, tipo, coordenadas,
               CAST(COALESCE(raio, 0) AS DOUBLE) AS raio,
               CAST(valor_entrega AS SIGNED) AS valor_entrega,
               CAST(COALESCE(status, 1) AS SIGNED) AS status
        FROM deliv_areas_entrega
        WHERE cliente_id = ?
        ORDER BY valor_entrega ASC, nome ASC
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    let payments = sqlx::query_as::<_, PaymentConfigDto>(
        r#"
        SELECT CAST(aceita_pix AS SIGNED) AS aceita_pix,
               CAST(aceita_cartao AS SIGNED) AS aceita_cartao,
               CAST(aceita_dinheiro AS SIGNED) AS aceita_dinheiro,
               chave_pix,
               nome_beneficiario
        FROM deliv_config_pagamentos
        WHERE cliente_id = ?
        LIMIT 1
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .unwrap_or(PaymentConfigDto {
        aceita_pix: 1,
        aceita_cartao: 1,
        aceita_dinheiro: 1,
        chave_pix: Some(String::new()),
        nome_beneficiario: Some(String::new()),
    });

    let printer: String = sqlx::query_scalar(
        "SELECT imp_descr FROM deliv_impressoras WHERE imp_cliente_id = ? LIMIT 1",
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .flatten()
    .unwrap_or_default();

    let ifood = sqlx::query_as::<_, IfoodConfigDto>(
        "SELECT ifood_merchant_id, CAST(COALESCE(ifood_connected, 0) AS SIGNED) AS ifood_connected FROM deliv_cliente WHERE id = ? LIMIT 1",
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?
    .unwrap_or(IfoodConfigDto {
        ifood_merchant_id: Some(String::new()),
        ifood_connected: 0,
    });

    Ok(Json(SettingsDto {
        hours,
        delivery,
        neighborhoods,
        km_ranges,
        areas,
        payments,
        printer,
        ifood,
    }))
}

#[derive(Deserialize)]
struct ThemePayload {
    layout_moderno: i32,
}

async fn save_theme(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<ThemePayload>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query(
        "INSERT INTO deliv_dados_entrega (de_cliente_id, layout_moderno) VALUES (?, ?) ON DUPLICATE KEY UPDATE layout_moderno = VALUES(layout_moderno)",
    )
    .bind(claims.cliente_id)
    .bind(p.layout_moderno)
    .execute(&state.db)
    .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct HoursPayload {
    func_dias: String,
    func_hora: String,
}

async fn save_hours(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<HoursPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query(
        "INSERT INTO deliv_funcionamento (func_cliente_id, func_dias, func_hora) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE func_dias = VALUES(func_dias), func_hora = VALUES(func_hora)",
    )
    .bind(claims.cliente_id)
    .bind(&p.func_dias)
    .bind(&p.func_hora)
    .execute(&state.db)
    .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct DeliveryPayload {
    tempo_balcao: String,
    tempo_entrega: String,
    enable_balcao: i32,
    enable_entrega: i32,
    enable_uber: Option<i32>,
    enable_agendamento: i32,
    pedido_minimo_valor_cents: Option<i32>,
    pedido_minimo_qtd: Option<i32>,
    valor_distancia: Option<i32>,
}

async fn save_delivery(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<DeliveryPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let min_val_reais = (p.pedido_minimo_valor_cents.unwrap_or(0) as f64) / 100.0;
    sqlx::query(
        r#"
        INSERT INTO deliv_dados_entrega
            (de_cliente_id, tempo_balcao, tempo_entrega, enable_balcao, enable_entrega,
             enable_uber, enable_agendamento, pedido_minimo_valor, pedido_minimo_qtd)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON DUPLICATE KEY UPDATE
          tempo_balcao = VALUES(tempo_balcao),
          tempo_entrega = VALUES(tempo_entrega),
          enable_balcao = VALUES(enable_balcao),
          enable_entrega = VALUES(enable_entrega),
          enable_uber = VALUES(enable_uber),
          enable_agendamento = VALUES(enable_agendamento),
          pedido_minimo_valor = VALUES(pedido_minimo_valor),
          pedido_minimo_qtd = VALUES(pedido_minimo_qtd)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(&p.tempo_balcao)
    .bind(&p.tempo_entrega)
    .bind(p.enable_balcao)
    .bind(p.enable_entrega)
    .bind(p.enable_uber.unwrap_or(0))
    .bind(p.enable_agendamento)
    .bind(min_val_reais)
    .bind(p.pedido_minimo_qtd.unwrap_or(0))
    .execute(&state.db)
    .await?;

    if let Some(vd) = p.valor_distancia {
        sqlx::query("UPDATE deliv_dados_entrega SET valor_distancia = ? WHERE de_cliente_id = ?")
            .bind(vd)
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await?;
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct FreightPayload {
    tipo_frete: String,
    taxa_fixa_cents: i32,
    distancia: i32,
    valor_distancia_cents: i32,
    frete_gratis_acima_cents: i32,
    neighborhoods: Option<Vec<NeighborhoodFeeInput>>,
    km_ranges: Option<Vec<KmRangeDto>>,
}

async fn save_freight(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<FreightPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let mut tx = state.db.begin().await?;

    sqlx::query(
        r#"
        INSERT INTO deliv_dados_entrega
            (de_cliente_id, tipo_frete, taxa_fixa, distancia, valor_distancia, frete_gratis_acima)
        VALUES (?, ?, ?, ?, ?, ?)
        ON DUPLICATE KEY UPDATE
          tipo_frete = VALUES(tipo_frete),
          taxa_fixa = VALUES(taxa_fixa),
          distancia = VALUES(distancia),
          valor_distancia = VALUES(valor_distancia),
          frete_gratis_acima = VALUES(frete_gratis_acima)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(&p.tipo_frete)
    .bind(p.taxa_fixa_cents)
    .bind(p.distancia)
    .bind(p.valor_distancia_cents)
    .bind(p.frete_gratis_acima_cents)
    .execute(&mut *tx)
    .await?;

    if let Some(items) = p.neighborhoods {
        sqlx::query("DELETE FROM deliv_entrega_bairro WHERE cliente_id = ?")
            .bind(claims.cliente_id)
            .execute(&mut *tx)
            .await?;
        for it in items {
            if it.valor_cents > 0 {
                sqlx::query(
                    "INSERT INTO deliv_entrega_bairro (cliente_id, bairro_id, valor) VALUES (?, ?, ?)",
                )
                .bind(claims.cliente_id)
                .bind(it.bairro_id)
                .bind(it.valor_cents)
                .execute(&mut *tx)
                .await?;
            }
        }
    }

    if let Some(ranges) = p.km_ranges {
        sqlx::query("DELETE FROM deliv_frete_faixas WHERE cliente_id = ?")
            .bind(claims.cliente_id)
            .execute(&mut *tx)
            .await?;
        for r in ranges {
            sqlx::query(
                "INSERT INTO deliv_frete_faixas (cliente_id, km_min, km_max, valor, gratis_acima, status) VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(claims.cliente_id)
            .bind(r.km_min)
            .bind(r.km_max)
            .bind(r.valor_cents)
            .bind(r.gratis_acima_cents)
            .bind(r.status)
            .execute(&mut *tx)
            .await?;
        }
    }

    tx.commit().await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct NeighborhoodFeeInput {
    bairro_id: i32,
    valor_cents: i32,
}

#[derive(Deserialize)]
struct CreateNeighborhoodPayload {
    bairro: String,
    valor_cents: i32,
}

async fn create_neighborhood(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<CreateNeighborhoodPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let nome = p.bairro.trim();
    if nome.is_empty() {
        return Err(crate::error::AppError::BadRequest(
            "Informe o nome do bairro.".into(),
        ));
    }
    let valor = p.valor_cents.max(0);

    let existing_id: Option<i32> = sqlx::query_scalar(
        "SELECT id FROM deliv_bairros WHERE LOWER(TRIM(bairro)) = LOWER(TRIM(?)) LIMIT 1",
    )
    .bind(nome)
    .fetch_optional(&state.db)
    .await?;

    let bairro_id = if let Some(id) = existing_id {
        id
    } else {
        let loc: Option<(Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT cidade, estado FROM deliv_cliente WHERE id = ? LIMIT 1",
        )
        .bind(claims.cliente_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
        let (cidade, estado) = loc
            .map(|(c, e)| {
                (
                    c.filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| "Fortaleza".to_string()),
                    e.filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| "CE".to_string()),
                )
            })
            .unwrap_or_else(|| ("Fortaleza".to_string(), "CE".to_string()));

        let res = sqlx::query(
            "INSERT INTO deliv_bairros (bairro, cidade, estado, lat, lng) VALUES (?, ?, ?, '', '')",
        )
        .bind(nome)
        .bind(&cidade)
        .bind(&estado)
        .execute(&state.db)
        .await?;
        res.last_insert_id() as i32
    };

    sqlx::query(
        "DELETE FROM deliv_entrega_bairro WHERE cliente_id = ? AND bairro_id = ?",
    )
    .bind(claims.cliente_id)
    .bind(bairro_id)
    .execute(&state.db)
    .await?;

    sqlx::query(
        "INSERT INTO deliv_entrega_bairro (cliente_id, bairro_id, valor) VALUES (?, ?, ?)",
    )
    .bind(claims.cliente_id)
    .bind(bairro_id)
    .bind(valor)
    .execute(&state.db)
    .await?;

    Ok(Json(serde_json::json!({
        "ok": true,
        "bairro_id": bairro_id,
        "bairro": nome,
        "valor_cents": valor,
    })))
}

async fn delete_neighborhood(
    State(state): State<AppState>,
    claims: Claims,
    Path(bairro_id): Path<i32>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query(
        "DELETE FROM deliv_entrega_bairro WHERE cliente_id = ? AND bairro_id = ?",
    )
    .bind(claims.cliente_id)
    .bind(bairro_id)
    .execute(&state.db)
    .await?;

    // Se nenhum outro restaurante usa este bairro, limpa de deliv_bairros
    let refs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM deliv_entrega_bairro WHERE bairro_id = ?",
    )
    .bind(bairro_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or(1);
    if refs == 0 {
        let _ = sqlx::query("DELETE FROM deliv_bairros WHERE id = ?")
            .bind(bairro_id)
            .execute(&state.db)
            .await;
    }

    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn save_neighborhood_fees(
    State(state): State<AppState>,
    claims: Claims,
    Json(items): Json<Vec<NeighborhoodFeeInput>>,
) -> ApiResult<Json<serde_json::Value>> {
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM deliv_entrega_bairro WHERE cliente_id = ?")
        .bind(claims.cliente_id)
        .execute(&mut *tx)
        .await?;
    for it in items {
        if it.valor_cents > 0 {
            sqlx::query(
                "INSERT INTO deliv_entrega_bairro (cliente_id, bairro_id, valor) VALUES (?, ?, ?)",
            )
            .bind(claims.cliente_id)
            .bind(it.bairro_id)
            .bind(it.valor_cents)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct PaymentPayload {
    aceita_pix: i32,
    aceita_cartao: i32,
    aceita_dinheiro: i32,
    chave_pix: String,
    nome_beneficiario: Option<String>,
    enable_picpay: Option<i32>,
    picpay: Option<String>,
    formas_pagamento: Option<Value>,
}

async fn save_payments(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<PaymentPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query(
        r#"
        INSERT INTO deliv_config_pagamentos
            (cliente_id, aceita_pix, aceita_cartao, aceita_dinheiro, chave_pix, nome_beneficiario)
        VALUES (?, ?, ?, ?, ?, ?)
        ON DUPLICATE KEY UPDATE
          aceita_pix = VALUES(aceita_pix),
          aceita_cartao = VALUES(aceita_cartao),
          aceita_dinheiro = VALUES(aceita_dinheiro),
          chave_pix = VALUES(chave_pix),
          nome_beneficiario = VALUES(nome_beneficiario)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(p.aceita_pix)
    .bind(p.aceita_cartao)
    .bind(p.aceita_dinheiro)
    .bind(&p.chave_pix)
    .bind(p.nome_beneficiario.unwrap_or_default())
    .execute(&state.db)
    .await?;

    let formas_json = p
        .formas_pagamento
        .map(|v| v.to_string())
        .unwrap_or_else(|| "{}".into());

    sqlx::query(
        r#"
        INSERT INTO deliv_dados_entrega (de_cliente_id, enable_picpay, picpay, formas_pagamento)
        VALUES (?, ?, ?, ?)
        ON DUPLICATE KEY UPDATE
          enable_picpay = VALUES(enable_picpay),
          picpay = VALUES(picpay),
          formas_pagamento = VALUES(formas_pagamento)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(p.enable_picpay.unwrap_or(0))
    .bind(p.picpay.unwrap_or_default())
    .bind(&formas_json)
    .execute(&state.db)
    .await?;

    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct PrinterPayload {
    imp_descr: String,
    exibir_codigo_produto: Option<i32>,
}

async fn save_printer(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<PrinterPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let existing: Option<i32> = sqlx::query_scalar(
        "SELECT id FROM deliv_impressoras WHERE imp_cliente_id = ? LIMIT 1",
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;

    if let Some(id) = existing {
        sqlx::query("UPDATE deliv_impressoras SET imp_descr = ? WHERE id = ?")
            .bind(&p.imp_descr)
            .bind(id)
            .execute(&state.db)
            .await?;
    } else {
        sqlx::query("INSERT INTO deliv_impressoras (imp_cliente_id, imp_descr) VALUES (?, ?)")
            .bind(claims.cliente_id)
            .bind(&p.imp_descr)
            .execute(&state.db)
            .await?;
    }

    if let Some(exibir) = p.exibir_codigo_produto {
        sqlx::query(
            "INSERT INTO deliv_dados_entrega (de_cliente_id, exibir_codigo_produto) VALUES (?, ?) ON DUPLICATE KEY UPDATE exibir_codigo_produto = VALUES(exibir_codigo_produto)",
        )
        .bind(claims.cliente_id)
        .bind(exibir)
        .execute(&state.db)
        .await?;
    }

    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct IfoodPayload {
    ifood_merchant_id: String,
    ifood_connected: Option<i32>,
}

async fn save_ifood(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<IfoodPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let connected = p.ifood_connected.unwrap_or(0);
    sqlx::query(
        "UPDATE deliv_cliente SET ifood_merchant_id = ?, ifood_connected = ? WHERE id = ?",
    )
    .bind(p.ifood_merchant_id.trim())
    .bind(connected)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}


#[derive(Deserialize)]
struct CreateAreaPayload {
    nome: String,
    tipo: Option<String>,
    coordenadas: Option<String>,
    raio: Option<f64>,
    valor_entrega_cents: i32,
}

async fn create_delivery_area(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<CreateAreaPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let nome = p.nome.trim();
    if nome.is_empty() {
        return Err(crate::error::AppError::BadRequest(
            "Informe o nome da área de entrega.".into(),
        ));
    }
    let tipo = p.tipo.unwrap_or_else(|| "CIRCLE".into());
    let raio = p.raio.unwrap_or(2000.0).max(100.0);
    let valor = p.valor_entrega_cents.max(0);

    let res = sqlx::query(
        "INSERT INTO deliv_areas_entrega (cliente_id, nome, tipo, coordenadas, raio, valor_entrega, status) VALUES (?, ?, ?, ?, ?, ?, 1)",
    )
    .bind(claims.cliente_id)
    .bind(nome)
    .bind(&tipo)
    .bind(&p.coordenadas)
    .bind(raio)
    .bind(valor)
    .execute(&state.db)
    .await?;

    Ok(Json(serde_json::json!({ "ok": true, "id": res.last_insert_id() })))
}

async fn delete_delivery_area(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query("DELETE FROM deliv_areas_entrega WHERE id = ? AND cliente_id = ?")
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

// ======================= FIDELIDADE (PONTOS) =======================

pub async fn ensure_loyalty_tables(db: &sqlx::MySqlPool) {
    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_fidelidade_config (
            cliente_id INT PRIMARY KEY,
            ativo TINYINT(1) NOT NULL DEFAULT 0,
            modo VARCHAR(20) NOT NULL DEFAULT 'pontos',
            pontos_por_real DECIMAL(8,2) NOT NULL DEFAULT 1.00,
            pontos_min_resgate INT NOT NULL DEFAULT 100,
            valor_desconto_cents INT NOT NULL DEFAULT 1000,
            max_desconto_percent INT NOT NULL DEFAULT 50,
            validade_dias INT NOT NULL DEFAULT 180,
            pedido_minimo_cents INT NOT NULL DEFAULT 0,
            bonus_cadastro INT NOT NULL DEFAULT 0,
            resgate_automatico TINYINT(1) NOT NULL DEFAULT 1
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;
    let _ = sqlx::query("ALTER TABLE deliv_fidelidade_config ADD COLUMN IF NOT EXISTS modo VARCHAR(20) NOT NULL DEFAULT 'pontos'").execute(db).await;
    let _ = sqlx::query("ALTER TABLE deliv_fidelidade_config ADD COLUMN IF NOT EXISTS pedido_minimo_cents INT NOT NULL DEFAULT 0").execute(db).await;
    let _ = sqlx::query("ALTER TABLE deliv_fidelidade_config ADD COLUMN IF NOT EXISTS bonus_cadastro INT NOT NULL DEFAULT 0").execute(db).await;
    let _ = sqlx::query("ALTER TABLE deliv_fidelidade_config ADD COLUMN IF NOT EXISTS resgate_automatico TINYINT(1) NOT NULL DEFAULT 1").execute(db).await;
    let _ = sqlx::query("ALTER TABLE deliv_fidelidade_config ADD COLUMN IF NOT EXISTS cartao_titulo VARCHAR(80) NOT NULL DEFAULT 'Cartão Fidelidade'").execute(db).await;
    let _ = sqlx::query("ALTER TABLE deliv_fidelidade_config ADD COLUMN IF NOT EXISTS cartao_subtitulo VARCHAR(140) NOT NULL DEFAULT ''").execute(db).await;
    let _ = sqlx::query("ALTER TABLE deliv_fidelidade_config ADD COLUMN IF NOT EXISTS cartao_cor_fundo VARCHAR(20) NOT NULL DEFAULT '#0f172a'").execute(db).await;
    let _ = sqlx::query("ALTER TABLE deliv_fidelidade_config ADD COLUMN IF NOT EXISTS cartao_cor_destaque VARCHAR(20) NOT NULL DEFAULT '#f59e0b'").execute(db).await;
    let _ = sqlx::query("ALTER TABLE deliv_fidelidade_config ADD COLUMN IF NOT EXISTS cartao_icone VARCHAR(16) NOT NULL DEFAULT '★'").execute(db).await;

    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_fidelidade_saldo (
            cliente_id INT NOT NULL,
            user_id INT NOT NULL,
            pontos INT NOT NULL DEFAULT 0,
            total_ganho INT NOT NULL DEFAULT 0,
            total_resgatado INT NOT NULL DEFAULT 0,
            updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
            PRIMARY KEY (cliente_id, user_id)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;

    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_fidelidade_extrato (
            id INT AUTO_INCREMENT PRIMARY KEY,
            cliente_id INT NOT NULL,
            user_id INT NOT NULL,
            pedido_num INT NULL,
            tipo VARCHAR(20) NOT NULL,
            pontos INT NOT NULL,
            descricao VARCHAR(255) NOT NULL DEFAULT '',
            created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
            INDEX idx_fid_ext (cliente_id, user_id)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;
}

#[derive(Serialize, Deserialize, Clone)]
pub struct LoyaltyConfigDto {
    pub ativo: bool,
    #[serde(default = "default_loyalty_modo")]
    pub modo: String, // "carimbos" | "pontos"
    pub pontos_por_real: f64,
    pub pontos_min_resgate: i32,
    pub valor_desconto_cents: i32,
    pub max_desconto_percent: i32,
    pub validade_dias: i32,
    #[serde(default)]
    pub pedido_minimo_cents: i32,
    #[serde(default)]
    pub bonus_cadastro: i32,
    #[serde(default = "default_loyalty_auto")]
    pub resgate_automatico: bool,
    #[serde(default = "default_card_titulo")]
    pub cartao_titulo: String,
    #[serde(default)]
    pub cartao_subtitulo: String,
    #[serde(default = "default_card_bg")]
    pub cartao_cor_fundo: String,
    #[serde(default = "default_card_accent")]
    pub cartao_cor_destaque: String,
    #[serde(default = "default_card_icon")]
    pub cartao_icone: String,
}

fn default_loyalty_modo() -> String {
    "pontos".to_string()
}

fn default_loyalty_auto() -> bool {
    true
}

fn default_card_titulo() -> String {
    "Cartão Fidelidade".to_string()
}

fn default_card_bg() -> String {
    "#0f172a".to_string()
}

fn default_card_accent() -> String {
    "#f59e0b".to_string()
}

fn default_card_icon() -> String {
    "★".to_string()
}

impl Default for LoyaltyConfigDto {
    fn default() -> Self {
        Self {
            ativo: false,
            modo: "carimbos".to_string(),
            pontos_por_real: 1.0,
            pontos_min_resgate: 10,
            valor_desconto_cents: 2000,
            max_desconto_percent: 100,
            validade_dias: 180,
            pedido_minimo_cents: 2000,
            bonus_cadastro: 1,
            resgate_automatico: true,
            cartao_titulo: default_card_titulo(),
            cartao_subtitulo: String::new(),
            cartao_cor_fundo: default_card_bg(),
            cartao_cor_destaque: default_card_accent(),
            cartao_icone: default_card_icon(),
        }
    }
}

#[derive(FromRow)]
struct LoyaltyConfigRow {
    ativo: i32,
    modo: String,
    pontos_por_real: f64,
    pontos_min_resgate: i32,
    valor_desconto_cents: i32,
    max_desconto_percent: i32,
    validade_dias: i32,
    pedido_minimo_cents: i32,
    bonus_cadastro: i32,
    resgate_automatico: i32,
    cartao_titulo: String,
    cartao_subtitulo: String,
    cartao_cor_fundo: String,
    cartao_cor_destaque: String,
    cartao_icone: String,
}

pub async fn get_loyalty_config_for_client(
    db: &sqlx::MySqlPool,
    cliente_id: i32,
) -> LoyaltyConfigDto {
    ensure_loyalty_tables(db).await;
    let row: Option<LoyaltyConfigRow> = sqlx::query_as(
        r#"
        SELECT
            CAST(ativo AS SIGNED) AS ativo,
            COALESCE(NULLIF(modo, ''), 'pontos') AS modo,
            CAST(pontos_por_real AS DOUBLE) AS pontos_por_real,
            pontos_min_resgate,
            valor_desconto_cents,
            max_desconto_percent,
            validade_dias,
            CAST(COALESCE(pedido_minimo_cents, 0) AS SIGNED) AS pedido_minimo_cents,
            CAST(COALESCE(bonus_cadastro, 0) AS SIGNED) AS bonus_cadastro,
            CAST(COALESCE(resgate_automatico, 1) AS SIGNED) AS resgate_automatico,
            COALESCE(NULLIF(cartao_titulo, ''), 'Cartão Fidelidade') AS cartao_titulo,
            COALESCE(cartao_subtitulo, '') AS cartao_subtitulo,
            COALESCE(NULLIF(cartao_cor_fundo, ''), '#0f172a') AS cartao_cor_fundo,
            COALESCE(NULLIF(cartao_cor_destaque, ''), '#f59e0b') AS cartao_cor_destaque,
            COALESCE(NULLIF(cartao_icone, ''), '★') AS cartao_icone
        FROM deliv_fidelidade_config
        WHERE cliente_id = ?
        LIMIT 1
        "#,
    )
    .bind(cliente_id)
    .fetch_optional(db)
    .await
    .unwrap_or(None);

    match row {
        Some(r) => LoyaltyConfigDto {
            ativo: r.ativo == 1,
            modo: if r.modo == "carimbos" { "carimbos".into() } else { "pontos".into() },
            pontos_por_real: r.pontos_por_real.max(0.0),
            pontos_min_resgate: r.pontos_min_resgate.max(1),
            valor_desconto_cents: r.valor_desconto_cents.max(0),
            max_desconto_percent: r.max_desconto_percent.clamp(1, 100),
            validade_dias: r.validade_dias.max(0),
            pedido_minimo_cents: r.pedido_minimo_cents.max(0),
            bonus_cadastro: r.bonus_cadastro.max(0),
            resgate_automatico: r.resgate_automatico != 0,
            cartao_titulo: r.cartao_titulo,
            cartao_subtitulo: r.cartao_subtitulo,
            cartao_cor_fundo: r.cartao_cor_fundo,
            cartao_cor_destaque: r.cartao_cor_destaque,
            cartao_icone: r.cartao_icone,
        },
        None => LoyaltyConfigDto::default(),
    }
}

pub async fn grant_welcome_loyalty_bonus(
    db: &sqlx::MySqlPool,
    cliente_id: i32,
    user_id: i32,
) -> i32 {
    let cfg = get_loyalty_config_for_client(db, cliente_id).await;
    if !cfg.ativo || cfg.bonus_cadastro <= 0 {
        return 0;
    }
    let already: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM deliv_fidelidade_extrato WHERE cliente_id = ? AND user_id = ? AND tipo = 'boas_vindas'",
    )
    .bind(cliente_id)
    .bind(user_id)
    .fetch_one(db)
    .await
    .unwrap_or(0);
    if already > 0 {
        return 0;
    }
    let bonus = cfg.bonus_cadastro;
    let unit = if cfg.modo == "carimbos" { "carimbo(s)" } else { "ponto(s)" };
    let _ = sqlx::query(
        r#"
        INSERT INTO deliv_fidelidade_saldo (cliente_id, user_id, pontos, total_ganho, total_resgatado)
        VALUES (?, ?, ?, ?, 0)
        ON DUPLICATE KEY UPDATE
          pontos = pontos + ?,
          total_ganho = total_ganho + ?
        "#,
    )
    .bind(cliente_id)
    .bind(user_id)
    .bind(bonus)
    .bind(bonus)
    .bind(bonus)
    .bind(bonus)
    .execute(db)
    .await;
    let _ = sqlx::query(
        "INSERT INTO deliv_fidelidade_extrato (cliente_id, user_id, pedido_num, tipo, pontos, descricao) VALUES (?, ?, 0, 'boas_vindas', ?, ?)",
    )
    .bind(cliente_id)
    .bind(user_id)
    .bind(bonus)
    .bind(format!("Bônus de boas-vindas: +{} {}", bonus, unit))
    .execute(db)
    .await;
    bonus
}

pub async fn get_customer_loyalty_points(
    db: &sqlx::MySqlPool,
    cliente_id: i32,
    user_id: i32,
) -> i32 {
    ensure_loyalty_tables(db).await;
    sqlx::query_scalar::<_, i32>(
        "SELECT CAST(COALESCE(pontos, 0) AS SIGNED) FROM deliv_fidelidade_saldo WHERE cliente_id = ? AND user_id = ? LIMIT 1",
    )
    .bind(cliente_id)
    .bind(user_id)
    .fetch_optional(db)
    .await
    .unwrap_or(None)
    .unwrap_or(0)
    .max(0)
}

/// Deduz pontos resgatados e credita pontos ganhos pelo pedido. Retorna (pontos_ganhos, novo_saldo).
pub async fn apply_loyalty_for_order(
    db: &sqlx::MySqlPool,
    cliente_id: i32,
    user_id: i32,
    pedido_num: i32,
    paid_subtotal_cents: i32,
    redeemed_points: i32,
    credit_earned: bool,
) -> (i32, i32) {
    let cfg = get_loyalty_config_for_client(db, cliente_id).await;
    if !cfg.ativo {
        return (0, get_customer_loyalty_points(db, cliente_id, user_id).await);
    }

    if redeemed_points > 0 {
        let already_redeemed: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM deliv_fidelidade_extrato WHERE cliente_id = ? AND user_id = ? AND pedido_num = ? AND tipo = 'resgate'",
        )
        .bind(cliente_id)
        .bind(user_id)
        .bind(pedido_num)
        .fetch_one(db)
        .await
        .unwrap_or(0);
        if already_redeemed == 0 {
            let _ = sqlx::query(
                r#"
                INSERT INTO deliv_fidelidade_saldo (cliente_id, user_id, pontos, total_ganho, total_resgatado)
                VALUES (?, ?, 0, 0, ?)
                ON DUPLICATE KEY UPDATE
                  pontos = GREATEST(0, pontos - ?),
                  total_resgatado = total_resgatado + ?
                "#,
            )
            .bind(cliente_id)
            .bind(user_id)
            .bind(redeemed_points)
            .bind(redeemed_points)
            .bind(redeemed_points)
            .execute(db)
            .await;

            let unit_label = if cfg.modo == "carimbos" { "carimbos" } else { "pts" };
            let _ = sqlx::query(
                "INSERT INTO deliv_fidelidade_extrato (cliente_id, user_id, pedido_num, tipo, pontos, descricao) VALUES (?, ?, ?, 'resgate', ?, ?)",
            )
            .bind(cliente_id)
            .bind(user_id)
            .bind(pedido_num)
            .bind(-redeemed_points)
            .bind(format!("Resgate de {} {} no pedido #{}", redeemed_points, unit_label, pedido_num))
            .execute(db)
            .await;
        }
    }

    let already_earned: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM deliv_fidelidade_extrato WHERE cliente_id = ? AND user_id = ? AND pedido_num = ? AND tipo = 'ganho'",
    )
    .bind(cliente_id)
    .bind(user_id)
    .bind(pedido_num)
    .fetch_one(db)
    .await
    .unwrap_or(0);

    let meets_min = cfg.pedido_minimo_cents <= 0 || paid_subtotal_cents >= cfg.pedido_minimo_cents;
    let earned = if !credit_earned || already_earned > 0 || !meets_min {
        0
    } else if cfg.modo == "carimbos" {
        1
    } else {
        ((paid_subtotal_cents.max(0) as f64 / 100.0) * cfg.pontos_por_real).floor() as i32
    };
    if earned > 0 {
        let _ = sqlx::query(
            r#"
            INSERT INTO deliv_fidelidade_saldo (cliente_id, user_id, pontos, total_ganho, total_resgatado)
            VALUES (?, ?, ?, ?, 0)
            ON DUPLICATE KEY UPDATE
              pontos = pontos + ?,
              total_ganho = total_ganho + ?
            "#,
        )
        .bind(cliente_id)
        .bind(user_id)
        .bind(earned)
        .bind(earned)
        .bind(earned)
        .bind(earned)
        .execute(db)
        .await;

        let earn_desc = if cfg.modo == "carimbos" {
            format!("Carimbo ganho no pedido #{}", pedido_num)
        } else {
            format!("Pontos ganhos no pedido #{}", pedido_num)
        };
        let _ = sqlx::query(
            "INSERT INTO deliv_fidelidade_extrato (cliente_id, user_id, pedido_num, tipo, pontos, descricao) VALUES (?, ?, ?, 'ganho', ?, ?)",
        )
        .bind(cliente_id)
        .bind(user_id)
        .bind(pedido_num)
        .bind(earned)
        .bind(earn_desc)
        .execute(db)
        .await;
    }

    let new_balance = get_customer_loyalty_points(db, cliente_id, user_id).await;
    (earned, new_balance)
}

#[derive(FromRow, Serialize)]
struct LoyaltyCustomerRow {
    user_id: i32,
    nome: String,
    celular: String,
    pontos: i32,
    total_ganho: i32,
    total_resgatado: i32,
}

async fn get_loyalty_admin(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<serde_json::Value>> {
    let config = get_loyalty_config_for_client(&state.db, claims.cliente_id).await;
    let customers = sqlx::query_as::<_, LoyaltyCustomerRow>(
        r#"
        SELECT s.user_id,
               COALESCE(u.nome, 'Cliente') AS nome,
               COALESCE(u.celular, '') AS celular,
               CAST(s.pontos AS SIGNED) AS pontos,
               CAST(s.total_ganho AS SIGNED) AS total_ganho,
               CAST(s.total_resgatado AS SIGNED) AS total_resgatado
        FROM deliv_fidelidade_saldo AS s
        JOIN deliv_user AS u ON u.id = s.user_id
        WHERE s.cliente_id = ?
        ORDER BY s.pontos DESC, s.total_ganho DESC
        LIMIT 100
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    Ok(Json(serde_json::json!({
        "config": config,
        "customers": customers,
    })))
}

async fn save_loyalty_config(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<LoyaltyConfigDto>,
) -> ApiResult<Json<serde_json::Value>> {
    ensure_loyalty_tables(&state.db).await;
    let modo_clean = if p.modo == "carimbos" { "carimbos" } else { "pontos" };
    let titulo_clean = {
        let t = p.cartao_titulo.trim();
        if t.is_empty() { "Cartão Fidelidade".to_string() } else { t.chars().take(80).collect() }
    };
    let subtitulo_clean: String = p.cartao_subtitulo.trim().chars().take(140).collect();
    let cor_fundo_clean = {
        let c = p.cartao_cor_fundo.trim();
        if c.starts_with('#') && (c.len() == 4 || c.len() == 7) { c.to_string() } else { "#0f172a".to_string() }
    };
    let cor_destaque_clean = {
        let c = p.cartao_cor_destaque.trim();
        if c.starts_with('#') && (c.len() == 4 || c.len() == 7) { c.to_string() } else { "#f59e0b".to_string() }
    };
    let icone_clean = {
        let ic = p.cartao_icone.trim();
        if ic.is_empty() { "star".to_string() } else { ic.chars().take(16).collect() }
    };
    sqlx::query(
        r#"
        INSERT INTO deliv_fidelidade_config
            (cliente_id, ativo, modo, pontos_por_real, pontos_min_resgate, valor_desconto_cents, max_desconto_percent, validade_dias, pedido_minimo_cents, bonus_cadastro, resgate_automatico, cartao_titulo, cartao_subtitulo, cartao_cor_fundo, cartao_cor_destaque, cartao_icone)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON DUPLICATE KEY UPDATE
            ativo = VALUES(ativo),
            modo = VALUES(modo),
            pontos_por_real = VALUES(pontos_por_real),
            pontos_min_resgate = VALUES(pontos_min_resgate),
            valor_desconto_cents = VALUES(valor_desconto_cents),
            max_desconto_percent = VALUES(max_desconto_percent),
            validade_dias = VALUES(validade_dias),
            pedido_minimo_cents = VALUES(pedido_minimo_cents),
            bonus_cadastro = VALUES(bonus_cadastro),
            resgate_automatico = VALUES(resgate_automatico),
            cartao_titulo = VALUES(cartao_titulo),
            cartao_subtitulo = VALUES(cartao_subtitulo),
            cartao_cor_fundo = VALUES(cartao_cor_fundo),
            cartao_cor_destaque = VALUES(cartao_cor_destaque),
            cartao_icone = VALUES(cartao_icone)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(if p.ativo { 1 } else { 0 })
    .bind(modo_clean)
    .bind(p.pontos_por_real.max(0.0))
    .bind(p.pontos_min_resgate.max(1))
    .bind(p.valor_desconto_cents.max(0))
    .bind(p.max_desconto_percent.clamp(1, 100))
    .bind(p.validade_dias.max(0))
    .bind(p.pedido_minimo_cents.max(0))
    .bind(p.bonus_cadastro.max(0))
    .bind(if p.resgate_automatico { 1 } else { 0 })
    .bind(titulo_clean)
    .bind(subtitulo_clean)
    .bind(cor_fundo_clean)
    .bind(cor_destaque_clean)
    .bind(icone_clean)
    .execute(&state.db)
    .await?;

    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct AdjustLoyaltyPayload {
    user_id: i32,
    delta: i32,
    motivo: Option<String>,
}

async fn adjust_loyalty_points(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<AdjustLoyaltyPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    ensure_loyalty_tables(&state.db).await;
    if p.delta == 0 {
        return Err(crate::error::AppError::BadRequest(
            "Informe uma variação diferente de zero.".into(),
        ));
    }
    let ganho = p.delta.max(0);
    let resg = (-p.delta).max(0);
    sqlx::query(
        r#"
        INSERT INTO deliv_fidelidade_saldo (cliente_id, user_id, pontos, total_ganho, total_resgatado)
        VALUES (?, ?, GREATEST(0, ?), ?, ?)
        ON DUPLICATE KEY UPDATE
            pontos = GREATEST(0, pontos + ?),
            total_ganho = total_ganho + ?,
            total_resgatado = total_resgatado + ?
        "#,
    )
    .bind(claims.cliente_id)
    .bind(p.user_id)
    .bind(p.delta)
    .bind(ganho)
    .bind(resg)
    .bind(p.delta)
    .bind(ganho)
    .bind(resg)
    .execute(&state.db)
    .await?;

    let motivo = p
        .motivo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Ajuste manual pelo painel");
    let _ = sqlx::query(
        "INSERT INTO deliv_fidelidade_extrato (cliente_id, user_id, pedido_num, tipo, pontos, descricao) VALUES (?, ?, NULL, 'ajuste', ?, ?)",
    )
    .bind(claims.cliente_id)
    .bind(p.user_id)
    .bind(p.delta)
    .bind(motivo)
    .execute(&state.db)
    .await;

    let saldo = get_customer_loyalty_points(&state.db, claims.cliente_id, p.user_id).await;
    Ok(Json(serde_json::json!({ "ok": true, "pontos": saldo })))
}

// ======================= IMPRESSORAS POR SETOR / CATEGORIA =======================

pub async fn ensure_printers_table(db: &sqlx::MySqlPool) {
    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_impressoras_setor (
            id INT AUTO_INCREMENT PRIMARY KEY,
            cliente_id INT NOT NULL,
            nome VARCHAR(120) NOT NULL,
            printer_name VARCHAR(160) NOT NULL DEFAULT '',
            modo VARCHAR(20) NOT NULL DEFAULT 'completa',
            categoria_ids TEXT NOT NULL,
            largura_mm INT NOT NULL DEFAULT 80,
            vias INT NOT NULL DEFAULT 1,
            auto_print TINYINT(1) NOT NULL DEFAULT 1,
            ativo TINYINT(1) NOT NULL DEFAULT 1,
            created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
            INDEX idx_imp_setor_cli (cliente_id)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;
}

#[derive(FromRow)]
struct SectorPrinterRow {
    id: i32,
    nome: String,
    printer_name: String,
    modo: String,
    categoria_ids: String,
    largura_mm: i32,
    vias: i32,
    auto_print: i32,
    ativo: i32,
}

#[derive(Serialize)]
struct SectorPrinterDto {
    id: i32,
    nome: String,
    printer_name: String,
    modo: String, // "completa" | "categoria"
    categoria_ids: Vec<i32>,
    largura_mm: i32,
    vias: i32,
    auto_print: bool,
    ativo: bool,
}

#[derive(Deserialize)]
struct SectorPrinterPayload {
    nome: String,
    printer_name: Option<String>,
    modo: Option<String>,
    categoria_ids: Option<Vec<i32>>,
    largura_mm: Option<i32>,
    vias: Option<i32>,
    auto_print: Option<bool>,
    ativo: Option<bool>,
}

async fn list_sector_printers(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<SectorPrinterDto>>> {
    ensure_printers_table(&state.db).await;
    let rows = sqlx::query_as::<_, SectorPrinterRow>(
        r#"
        SELECT id, nome, printer_name, modo, categoria_ids,
               CAST(largura_mm AS SIGNED) AS largura_mm,
               CAST(vias AS SIGNED) AS vias,
               CAST(auto_print AS SIGNED) AS auto_print,
               CAST(ativo AS SIGNED) AS ativo
        FROM deliv_impressoras_setor
        WHERE cliente_id = ?
        ORDER BY modo ASC, nome ASC
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(
        rows.into_iter()
            .map(|r| {
                let cats: Vec<i32> = serde_json::from_str(&r.categoria_ids).unwrap_or_default();
                SectorPrinterDto {
                    id: r.id,
                    nome: r.nome,
                    printer_name: r.printer_name,
                    modo: r.modo,
                    categoria_ids: cats,
                    largura_mm: r.largura_mm,
                    vias: r.vias.max(1),
                    auto_print: r.auto_print == 1,
                    ativo: r.ativo == 1,
                }
            })
            .collect(),
    ))
}

async fn create_sector_printer(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<SectorPrinterPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    ensure_printers_table(&state.db).await;
    let nome = p.nome.trim();
    if nome.is_empty() {
        return Err(crate::error::AppError::BadRequest(
            "Informe o nome do setor / impressora (ex.: Caixa, Cozinha, Bar).".into(),
        ));
    }
    let modo = match p.modo.as_deref() {
        Some("categoria") => "categoria",
        Some("ambas") => "ambas",
        _ => "completa",
    };
    let cats_json = serde_json::to_string(&p.categoria_ids.unwrap_or_default())
        .unwrap_or_else(|_| "[]".into());

    let res = sqlx::query(
        r#"
        INSERT INTO deliv_impressoras_setor
            (cliente_id, nome, printer_name, modo, categoria_ids, largura_mm, vias, auto_print, ativo)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(nome)
    .bind(p.printer_name.unwrap_or_default().trim())
    .bind(modo)
    .bind(&cats_json)
    .bind(p.largura_mm.unwrap_or(80).clamp(58, 80))
    .bind(p.vias.unwrap_or(1).clamp(1, 5))
    .bind(if p.auto_print.unwrap_or(true) { 1 } else { 0 })
    .bind(if p.ativo.unwrap_or(true) { 1 } else { 0 })
    .execute(&state.db)
    .await?;

    Ok(Json(serde_json::json!({ "ok": true, "id": res.last_insert_id() })))
}

async fn update_sector_printer(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(p): Json<SectorPrinterPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    ensure_printers_table(&state.db).await;
    let nome = p.nome.trim();
    if nome.is_empty() {
        return Err(crate::error::AppError::BadRequest(
            "Nome da impressora obrigatório.".into(),
        ));
    }
    let modo = match p.modo.as_deref() {
        Some("categoria") => "categoria",
        Some("ambas") => "ambas",
        _ => "completa",
    };
    let cats_json = serde_json::to_string(&p.categoria_ids.unwrap_or_default())
        .unwrap_or_else(|_| "[]".into());

    sqlx::query(
        r#"
        UPDATE deliv_impressoras_setor
        SET nome = ?, printer_name = ?, modo = ?, categoria_ids = ?,
            largura_mm = ?, vias = ?, auto_print = ?, ativo = ?
        WHERE id = ? AND cliente_id = ?
        "#,
    )
    .bind(nome)
    .bind(p.printer_name.unwrap_or_default().trim())
    .bind(modo)
    .bind(&cats_json)
    .bind(p.largura_mm.unwrap_or(80).clamp(58, 80))
    .bind(p.vias.unwrap_or(1).clamp(1, 5))
    .bind(if p.auto_print.unwrap_or(true) { 1 } else { 0 })
    .bind(if p.ativo.unwrap_or(true) { 1 } else { 0 })
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn delete_sector_printer(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
) -> ApiResult<Json<serde_json::Value>> {
    ensure_printers_table(&state.db).await;
    sqlx::query("DELETE FROM deliv_impressoras_setor WHERE id = ? AND cliente_id = ?")
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

// ======================= QZ TRAY (CERTIFICADO & ASSINATURA) =======================

fn read_qz_file(filename: &str) -> Result<String, crate::error::AppError> {
    let candidates = [
        std::path::PathBuf::from("certs").join(filename),
        std::path::PathBuf::from("backend/certs").join(filename),
    ];
    for path in &candidates {
        if let Ok(content) = std::fs::read_to_string(path) {
            return Ok(content);
        }
    }
    Err(crate::error::AppError::NotFound(format!(
        "Arquivo QZ Tray não encontrado: {filename}"
    )))
}

async fn qz_get_cert(_claims: Claims) -> ApiResult<String> {
    read_qz_file("cert.pem")
}

#[derive(Deserialize)]
struct QzSignPayload {
    request: String,
}

async fn qz_sign_request(
    _claims: Claims,
    Json(p): Json<QzSignPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    use base64::Engine as _;
    use rsa::pkcs1::DecodeRsaPrivateKey;
    use rsa::pkcs1v15::SigningKey;
    use rsa::pkcs8::DecodePrivateKey;
    use rsa::signature::{SignatureEncoding, Signer};
    use sha2::Sha256;

    let pem = read_qz_file("key.pem")?;
    let b64_body: String = pem
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("-----"))
        .collect();
    let der = base64::engine::general_purpose::STANDARD
        .decode(b64_body.as_bytes())
        .map_err(|e| crate::error::AppError::Internal(format!("Base64 da chave QZ inválido: {e}")))?;

    let private_key = rsa::RsaPrivateKey::from_pkcs8_der(&der)
        .or_else(|_| rsa::RsaPrivateKey::from_pkcs1_der(&der))
        .map_err(|e| {
            crate::error::AppError::Internal(format!("Chave privada QZ inválida: {e}"))
        })?;

    let signing_key = SigningKey::<Sha256>::new(private_key);
    let signature = signing_key.sign(p.request.as_bytes());
    let b64 = base64::engine::general_purpose::STANDARD.encode(signature.to_bytes());
    Ok(Json(serde_json::json!({ "signature": b64 })))
}

// ======================= PERSONALIZAÇÃO DA VIA DO PEDIDO =======================

#[derive(Serialize, Deserialize, Clone)]
pub struct ReceiptLayoutDto {
    #[serde(default)]
    pub header_title: String,
    #[serde(default)]
    pub header_subtitle: String,
    #[serde(default = "default_true_rl")]
    pub show_store_logo: bool,
    #[serde(default = "default_true_rl")]
    pub show_store_address: bool,
    #[serde(default = "default_true_rl")]
    pub show_order_number_big: bool,
    #[serde(default = "default_true_rl")]
    pub show_customer_phone: bool,
    #[serde(default = "default_true_rl")]
    pub show_customer_address: bool,
    #[serde(default = "default_true_rl")]
    pub show_item_obs: bool,
    #[serde(default = "default_font_normal")]
    pub font_size: String, // "normal" | "grande"
    #[serde(default = "default_sep_tracos")]
    pub separator_style: String, // "tracos" | "iguais" | "estrelas" | "pontos"
    #[serde(default = "default_footer_msg")]
    pub footer_message: String,
    #[serde(default)]
    pub footer_social: String,
    #[serde(default = "default_width_80")]
    pub paper_width_mm: i32,
    #[serde(default = "default_true_rl")]
    pub auto_cut: bool,
    #[serde(default = "default_true_rl")]
    pub open_drawer: bool,
    #[serde(default = "default_feed_4")]
    pub extra_feed_lines: i32,
    // Automação de Impressão e Comanda de Produção (Cozinha)
    #[serde(default)]
    pub auto_print_on_new_order: bool,
    #[serde(default = "default_true_rl")]
    pub print_kitchen_ticket: bool,
    #[serde(default = "default_one_rl")]
    pub kitchen_ticket_copies: i32,
    // Via de Produção (Cozinha)
    #[serde(default = "default_kitchen_title")]
    pub kitchen_title: String,
    #[serde(default = "default_font_grande")]
    pub kitchen_font_size: String, // "grande" | "normal"
    #[serde(default = "default_true_rl")]
    pub kitchen_show_customer: bool,
    #[serde(default)]
    pub kitchen_show_prices: bool,
    #[serde(default = "default_kitchen_footer")]
    pub kitchen_footer_message: String,
    // Via da Mesa (Conferência / Pedir a Conta)
    #[serde(default = "default_table_title")]
    pub table_title: String,
    #[serde(default = "default_true_rl")]
    pub table_show_open_time: bool,
    #[serde(default = "default_true_rl")]
    pub table_show_service_fee_suggestion: bool,
    #[serde(default = "default_service_pct_10")]
    pub table_service_fee_pct: i32,
    #[serde(default = "default_true_rl")]
    pub table_show_split: bool,
    #[serde(default = "default_table_footer")]
    pub table_footer_message: String,
}

fn default_true_rl() -> bool {
    true
}
fn default_font_normal() -> String {
    "normal".into()
}
fn default_sep_tracos() -> String {
    "tracos".into()
}
fn default_footer_msg() -> String {
    "Obrigado pela preferência!".into()
}
fn default_width_80() -> i32 {
    80
}
fn default_feed_4() -> i32 {
    4
}
fn default_one_rl() -> i32 {
    1
}
fn default_kitchen_title() -> String {
    "COMANDA DE PRODUCAO".into()
}
fn default_font_grande() -> String {
    "grande".into()
}
fn default_kitchen_footer() -> String {
    "Comanda de Producao — Conferir observacoes!".into()
}
fn default_table_title() -> String {
    "CONFERENCIA DE MESA".into()
}
fn default_service_pct_10() -> i32 {
    10
}
fn default_table_footer() -> String {
    "Conferencia de consumo - nao vale como documento fiscal.".into()
}

impl Default for ReceiptLayoutDto {
    fn default() -> Self {
        Self {
            header_title: String::new(),
            header_subtitle: String::new(),
            show_store_logo: true,
            show_store_address: true,
            show_order_number_big: true,
            show_customer_phone: true,
            show_customer_address: true,
            show_item_obs: true,
            font_size: "normal".into(),
            separator_style: "tracos".into(),
            footer_message: "Obrigado pela preferência!".into(),
            footer_social: String::new(),
            paper_width_mm: 80,
            auto_cut: true,
            open_drawer: true,
            extra_feed_lines: 4,
            auto_print_on_new_order: false,
            print_kitchen_ticket: true,
            kitchen_ticket_copies: 1,
            kitchen_title: default_kitchen_title(),
            kitchen_font_size: default_font_grande(),
            kitchen_show_customer: true,
            kitchen_show_prices: false,
            kitchen_footer_message: default_kitchen_footer(),
            table_title: default_table_title(),
            table_show_open_time: true,
            table_show_service_fee_suggestion: true,
            table_service_fee_pct: 10,
            table_show_split: true,
            table_footer_message: default_table_footer(),
        }
    }
}

async fn ensure_receipt_layout_table(db: &sqlx::MySqlPool) {
    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_cupom_layout (
            cliente_id INT PRIMARY KEY,
            config_json TEXT NOT NULL,
            updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;
}

async fn get_receipt_layout(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<ReceiptLayoutDto>> {
    ensure_receipt_layout_table(&state.db).await;
    let raw: Option<String> = sqlx::query_scalar(
        "SELECT config_json FROM deliv_cupom_layout WHERE cliente_id = ? LIMIT 1",
    )
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;

    let cfg = raw
        .as_deref()
        .and_then(|s| serde_json::from_str::<ReceiptLayoutDto>(s).ok())
        .unwrap_or_default();
    Ok(Json(cfg))
}

async fn save_receipt_layout(
    State(state): State<AppState>,
    claims: Claims,
    Json(mut p): Json<ReceiptLayoutDto>,
) -> ApiResult<Json<ReceiptLayoutDto>> {
    ensure_receipt_layout_table(&state.db).await;
    p.paper_width_mm = if p.paper_width_mm <= 58 { 58 } else { 80 };
    p.extra_feed_lines = p.extra_feed_lines.clamp(1, 10);
    p.table_service_fee_pct = p.table_service_fee_pct.clamp(0, 30);
    if p.font_size != "grande" {
        p.font_size = "normal".into();
    }
    if !matches!(
        p.separator_style.as_str(),
        "tracos" | "iguais" | "estrelas" | "pontos"
    ) {
        p.separator_style = "tracos".into();
    }
    let json_str = serde_json::to_string(&p).unwrap_or_else(|_| "{}".into());
    sqlx::query(
        r#"
        INSERT INTO deliv_cupom_layout (cliente_id, config_json)
        VALUES (?, ?)
        ON DUPLICATE KEY UPDATE config_json = VALUES(config_json)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(&json_str)
    .execute(&state.db)
    .await?;

    Ok(Json(p))
}
