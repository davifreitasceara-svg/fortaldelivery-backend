use axum::{
    extract::{Path, Query, State},
    routing::{delete, get, post, put},
    Json, Router,
};
use chrono::{Datelike, Local, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::FromRow;

use crate::{
    auth::md5_hex,
    error::{ApiResult, AppError},
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/stores/{sigla}", get(get_storefront))
        .route(
            "/stores/{sigla}/customer",
            get(lookup_customer_by_phone).post(register_or_login_customer),
        )
        .route(
            "/stores/{sigla}/customer/forgot-password",
            post(forgot_customer_password),
        )
        .route(
            "/stores/{sigla}/customer/verify-reset-code",
            post(verify_customer_reset_code),
        )
        .route(
            "/stores/{sigla}/customer/reset-password",
            post(reset_customer_password),
        )
        .route(
            "/stores/{sigla}/customer/addresses",
            post(save_customer_address),
        )
        .route(
            "/stores/{sigla}/customer/addresses/{addr_id}/select",
            put(select_customer_address),
        )
        .route(
            "/stores/{sigla}/customer/addresses/{addr_id}",
            delete(delete_customer_address),
        )
        .route("/stores/{sigla}/validate-coupon", post(validate_public_coupon))
        .route("/stores/{sigla}/mesa/{mesa}", get(get_public_table_comanda))
        .route("/stores/{sigla}/orders", post(place_order))
        .route("/track/{rastreio}", get(track_order))
}

#[derive(FromRow)]
struct StoreRow {
    id: i32,
    nome: String,
    sigla: String,
    whatsapp: Option<String>,
    endereco: Option<String>,
    numero: Option<String>,
    bairro: Option<String>,
    cidade: Option<String>,
    estado: Option<String>,
    logo: Option<String>,
    bkg: Option<String>,
    desc_landpage: Option<String>,
    lat: Option<String>,
    lng: Option<String>,
    ativo: i32,
    tempo_balcao: Option<String>,
    tempo_entrega: Option<String>,
    enable_balcao: Option<i32>,
    enable_entrega: Option<i32>,
    enable_uber: Option<i32>,
    enable_agendamento: Option<i32>,
    pedido_minimo_valor_cents: Option<i32>,
    pedido_minimo_qtd: Option<i32>,
    tipo_frete: Option<String>,
    taxa_fixa: Option<i32>,
    distancia: Option<i32>,
    valor_distancia: Option<i32>,
    frete_gratis_acima: Option<i32>,
    func_dias: Option<String>,
    func_hora: Option<String>,
    segmento: Option<String>,
}

#[derive(FromRow, Serialize)]
struct PublicKmRangeDto {
    km_min: f64,
    km_max: f64,
    valor_cents: i32,
    gratis_acima_cents: i32,
}

#[derive(FromRow, Serialize)]
struct PublicAreaDto {
    id: i32,
    nome: String,
    tipo: String,
    coordenadas: Option<String>,
    valor_cents: i32,
    raio: f64,
}

#[derive(FromRow, Serialize)]
struct NeighborhoodDto {
    bairro_id: i32,
    bairro: String,
    valor_cents: i32,
}

#[derive(FromRow, Serialize)]
struct PublicCategoryDto {
    cat_id: i32,
    cat_descr: String,
    cat_prioridade: i32,
    show_img: i32,
    display_mode: String,
    is_combo_cat: i32,
    cat_emoji: String,
    cat_img: String,
}

#[derive(FromRow)]
struct PublicProductRow {
    prd_id: i32,
    prd_codigo: i32,
    prd_descr: String,
    prd_obs: Option<String>,
    prd_preco: i32,
    prd_preco_promo: i32,
    prd_apartir: i32,
    prd_categoria: i32,
    prd_sub: i32,
    prd_adc_limit: i32,
    prd_adc_mult: i32,
    altera_peso: i32,
    peso_prd: i32,
    prd_img: Option<String>,
    prd_show_img: i32,
    tipo_produto: String,
    max_sabores: i32,
    regra_preco_sabores: String,
    qtd_step: i32,
    qtd_min: i32,
    unidade_label: String,
    exige_ponto_carne: i32,
    config_json: String,
}

#[derive(FromRow, Serialize, Clone)]
struct PublicAddonDto {
    adc_id: i32,
    adc_descr: String,
    adc_valor: i32,
}

#[derive(Serialize, Clone)]
struct PublicGroupDto {
    grp_id: i32,
    grp_titulo: String,
    is_qtd: i32,
    min_qtd: i32,
    addons: Vec<PublicAddonDto>,
}

#[derive(FromRow)]
struct ProductAddonLink {
    prd_id: i32,
    adc_id: i32,
    adc_descr: String,
    adc_valor: i32,
}

#[derive(FromRow)]
struct PublicGroupRow {
    grp_id: i32,
    grp_titulo: String,
    adc_id: Option<String>,
    #[sqlx(rename = "isQtd")]
    is_qtd: i32,
    #[sqlx(rename = "minQtd")]
    min_qtd: i32,
}

#[derive(Serialize)]
struct PublicProductDto {
    prd_id: i32,
    prd_codigo: i32,
    prd_descr: String,
    prd_obs: String,
    prd_preco: i32,
    prd_preco_promo: i32,
    prd_apartir: i32,
    prd_categoria: i32,
    prd_sub: i32,
    prd_adc_limit: i32,
    prd_adc_mult: i32,
    altera_peso: i32,
    peso_prd: i32,
    prd_img: String,
    addons: Vec<PublicAddonDto>,
    groups: Vec<PublicGroupDto>,
    tipo_produto: String,
    max_sabores: i32,
    regra_preco_sabores: String,
    qtd_step: i32,
    qtd_min: i32,
    unidade_label: String,
    exige_ponto_carne: i32,
    config_json: String,
}

#[derive(FromRow, Serialize)]
struct PublicSellerDto {
    vend_id: i32,
    vend_nome: String,
}

#[derive(Serialize)]
struct PublicCouponDto {
    cupom_codigo: String,
    percent_bps: i32,
    valid_until: Option<String>,
}

#[derive(Serialize)]
struct PublicPaymentConfigDto {
    aceita_pix: bool,
    aceita_cartao: bool,
    aceita_dinheiro: bool,
    chave_pix: String,
    nome_beneficiario: String,
    enable_picpay: bool,
    picpay: String,
    formas_pagamento: Value,
    gateway: crate::routes::payment_gateway::PublicGatewaySummary,
}

#[derive(Serialize)]
pub struct BusinessHourDayDto {
    day_index: usize,
    day_name: String,
    enabled: bool,
    open: String,
    close: String,
    is_today: bool,
}

#[derive(Serialize)]
struct StorefrontResponse {
    store: StoreInfo,
    is_open: bool,
    business_hours: Vec<BusinessHourDayDto>,
    next_open_label: Option<String>,
    today_hours_label: String,
    sellers: Vec<PublicSellerDto>,
    neighborhoods: Vec<NeighborhoodDto>,
    km_ranges: Vec<PublicKmRangeDto>,
    areas: Vec<PublicAreaDto>,
    categories: Vec<PublicCategoryDto>,
    products: Vec<PublicProductDto>,
    combos: Vec<crate::routes::menu::ComboDto>,
    coupons: Vec<PublicCouponDto>,
    theme: crate::routes::cadastros::StorefrontTheme,
    loyalty: crate::routes::reports_settings::LoyaltyConfigDto,
    payments: PublicPaymentConfigDto,
    gifts: Vec<crate::routes::engagement::PublicGiftDto>,
    rating_avg: f64,
    rating_count: i64,
}

#[derive(Serialize)]
struct StoreInfo {
    id: i32,
    nome: String,
    sigla: String,
    whatsapp: String,
    endereco_completo: String,
    logo: String,
    bkg: String,
    desc_landpage: String,
    tempo_balcao: String,
    tempo_entrega: String,
    enable_balcao: bool,
    enable_entrega: bool,
    enable_uber: bool,
    enable_agendamento: bool,
    pedido_minimo_valor_cents: i32,
    pedido_minimo_qtd: i32,
    default_fee_cents: i32,
    tipo_frete: String,
    taxa_fixa_cents: i32,
    frete_gratis_acima_cents: i32,
    distancia_max_km: i32,
    cidade: String,
    estado: String,
    lat: String,
    lng: String,
    segmento: String,
}

fn parse_time_range(range: &str) -> Option<(NaiveTime, NaiveTime, String, String)> {
    let parts: Vec<&str> = range.split('-').collect();
    if parts.len() != 2 {
        return None;
    }
    let open_s = parts[0].trim();
    let close_s = parts[1].trim();
    let open_t = NaiveTime::parse_from_str(open_s, "%H:%M").ok()?;
    let close_t = NaiveTime::parse_from_str(close_s, "%H:%M").ok()?;
    Some((open_t, close_t, open_s.to_string(), close_s.to_string()))
}

pub fn check_is_open(func_dias: Option<&str>, func_hora: Option<&str>) -> bool {
    let (Some(dias_str), Some(hora_str)) = (func_dias, func_hora) else {
        return true;
    };
    if dias_str.trim().is_empty() || hora_str.trim().is_empty() {
        return true;
    }
    let dias: Vec<&str> = dias_str.split('-').collect();
    let horas: Vec<&str> = hora_str.split('.').collect();
    let now = Local::now();
    // Monday = 0 .. Sunday = 6 (matches PHP date('N') - 1)
    let idx = now.weekday().num_days_from_monday() as usize;
    let cur = now.time();

    // 1. Check today's configured schedule
    if dias.get(idx).copied() == Some("1") {
        if let Some(range) = horas.get(idx) {
            if let Some((open_t, close_t, _, _)) = parse_time_range(range) {
                if open_t <= close_t {
                    if cur >= open_t && cur <= close_t {
                        return true;
                    }
                } else if cur >= open_t {
                    return true;
                }
            } else {
                return true;
            }
        } else {
            return true;
        }
    }

    // 2. Check yesterday's overnight shift tail (e.g. 18:00-02:00)
    let prev_idx = (idx + 6) % 7;
    if dias.get(prev_idx).copied() == Some("1") {
        if let Some(prev_range) = horas.get(prev_idx) {
            if let Some((prev_open, prev_close, _, _)) = parse_time_range(prev_range) {
                if prev_open > prev_close && cur <= prev_close {
                    return true;
                }
            }
        }
    }

    false
}

pub fn build_business_hours_summary(
    func_dias: Option<&str>,
    func_hora: Option<&str>,
) -> (Vec<BusinessHourDayDto>, Option<String>, String) {
    const DAY_NAMES: [&str; 7] = [
        "Segunda", "Terça", "Quarta", "Quinta", "Sexta", "Sábado", "Domingo",
    ];
    let now = Local::now();
    let today_idx = now.weekday().num_days_from_monday() as usize;
    let cur = now.time();

    let dias: Vec<&str> = func_dias
        .map(|s| s.split('-').collect())
        .unwrap_or_else(|| vec!["1"; 7]);
    let horas: Vec<&str> = func_hora
        .map(|s| s.split('.').collect())
        .unwrap_or_else(|| vec!["00:00-23:59"; 7]);

    let mut days = Vec::with_capacity(7);
    for i in 0..7 {
        let enabled = dias.get(i).copied() == Some("1");
        let (open, close) = horas
            .get(i)
            .and_then(|r| parse_time_range(r))
            .map(|(_, _, o, c)| (o, c))
            .unwrap_or_else(|| ("00:00".to_string(), "23:59".to_string()));
        days.push(BusinessHourDayDto {
            day_index: i,
            day_name: DAY_NAMES[i].to_string(),
            enabled,
            open,
            close,
            is_today: i == today_idx,
        });
    }

    let today_hours_label = if days[today_idx].enabled {
        format!("{} às {}", days[today_idx].open, days[today_idx].close)
    } else {
        "Fechado hoje".to_string()
    };

    // Find next opening slot
    let mut next_open_label: Option<String> = None;
    for offset in 0..7 {
        let idx = (today_idx + offset) % 7;
        let d = &days[idx];
        if !d.enabled {
            continue;
        }
        if offset == 0 {
            if let Ok(open_t) = NaiveTime::parse_from_str(&d.open, "%H:%M") {
                if cur < open_t {
                    next_open_label = Some(format!("Abre hoje às {}", d.open));
                    break;
                }
            }
        } else if offset == 1 {
            next_open_label = Some(format!("Abre amanhã às {}", d.open));
            break;
        } else {
            next_open_label = Some(format!("Abre na {} às {}", d.day_name, d.open));
            break;
        }
    }

    (days, next_open_label, today_hours_label)
}

async fn get_storefront(
    State(state): State<AppState>,
    Path(sigla): Path<String>,
) -> ApiResult<Json<StorefrontResponse>> {
    let _ = sqlx::query(
        "ALTER TABLE deliv_cliente ADD COLUMN IF NOT EXISTS segmento VARCHAR(160) NOT NULL DEFAULT 'misto'",
    )
    .execute(&state.db)
    .await;

    let store = sqlx::query_as::<_, StoreRow>(
        r#"
        SELECT c.id, c.nome, c.sigla, c.whatsapp, c.endereco, c.numero, c.bairro, c.cidade, c.estado, c.logo, c.bkg, c.desc_landpage, c.lat, c.lng, c.ativo,
               de.tempo_balcao, de.tempo_entrega, de.enable_balcao, de.enable_entrega,
               CAST(COALESCE(de.enable_uber, 0) AS SIGNED) AS enable_uber,
               CAST(COALESCE(de.enable_agendamento, 0) AS SIGNED) AS enable_agendamento,
               CAST(ROUND(COALESCE(de.pedido_minimo_valor, 0) * 100) AS SIGNED) AS pedido_minimo_valor_cents,
               CAST(COALESCE(de.pedido_minimo_qtd, 0) AS SIGNED) AS pedido_minimo_qtd,
               de.tipo_frete,
               CAST(COALESCE(de.taxa_fixa, 0) AS SIGNED) AS taxa_fixa,
               CAST(COALESCE(de.distancia, 12) AS SIGNED) AS distancia,
               CAST(COALESCE(de.valor_distancia, 600) AS SIGNED) AS valor_distancia,
               CAST(COALESCE(de.frete_gratis_acima, 0) AS SIGNED) AS frete_gratis_acima,
               df.func_dias, df.func_hora,
               COALESCE(NULLIF(c.segmento, ''), 'misto') AS segmento
        FROM deliv_cliente AS c
        LEFT JOIN deliv_dados_entrega AS de ON de.de_cliente_id = c.id
        LEFT JOIN deliv_funcionamento AS df ON df.func_cliente_id = c.id
        WHERE c.sigla = ?
        LIMIT 1
        "#,
    )
    .bind(sigla.trim())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Loja não encontrada".into()))?;

    if store.ativo == 0 {
        return Err(AppError::NotFound("Loja inativa".into()));
    }

    let is_open = check_is_open(store.func_dias.as_deref(), store.func_hora.as_deref());
    let (business_hours, next_open_label, today_hours_label) =
        build_business_hours_summary(store.func_dias.as_deref(), store.func_hora.as_deref());

    let neighborhoods = sqlx::query_as::<_, NeighborhoodDto>(
        r#"
        SELECT de.bairro_id, db.bairro, CAST(de.valor AS SIGNED) AS valor_cents
        FROM deliv_entrega_bairro AS de
        JOIN deliv_bairros AS db ON db.id = de.bairro_id
        WHERE de.cliente_id = ?
        ORDER BY db.bairro ASC
        "#,
    )
    .bind(store.id)
    .fetch_all(&state.db)
    .await?;

    crate::routes::menu::ensure_category_config_table(&state.db).await;

    let categories = sqlx::query_as::<_, PublicCategoryDto>(
        r#"
        SELECT c.cat_id, c.cat_descr, c.cat_prioridade,
               CAST(COALESCE(c.show_img, 1) AS SIGNED) AS show_img,
               COALESCE(cfg.display_mode, 'default') AS display_mode,
               CAST(COALESCE(cfg.is_combo_cat, 0) AS SIGNED) AS is_combo_cat,
               COALESCE(cfg.cat_emoji, '') AS cat_emoji,
               COALESCE(cfg.cat_img, '') AS cat_img
        FROM deliv_categorias AS c
        LEFT JOIN deliv_categoria_config AS cfg ON cfg.cat_id = c.cat_id
        WHERE c.cliente_id = ? AND c.cat_disponivel = 1
        ORDER BY c.cat_prioridade DESC, c.cat_descr ASC
        "#,
    )
    .bind(store.id)
    .fetch_all(&state.db)
    .await?;

    crate::routes::menu::ensure_product_promo_table(&state.db).await;
    crate::routes::menu::ensure_product_config_table(&state.db).await;

    let product_rows = sqlx::query_as::<_, PublicProductRow>(
        r#"
        SELECT p.prd_id, p.prd_codigo, p.prd_descr, p.prd_obs,
               CAST(p.prd_preco AS SIGNED) AS prd_preco,
               CAST(COALESCE(pr.preco_promo_cents, 0) AS SIGNED) AS prd_preco_promo,
               CAST(COALESCE(p.prd_apartir, 0) AS SIGNED) AS prd_apartir,
               p.prd_categoria,
               CAST(COALESCE(p.prd_sub, 0) AS SIGNED) AS prd_sub,
               CAST(COALESCE(p.prd_adc_limit, 0) AS SIGNED) AS prd_adc_limit,
               CAST(COALESCE(p.prd_adc_mult, 1) AS SIGNED) AS prd_adc_mult,
               CAST(COALESCE(p.altera_peso, 0) AS SIGNED) AS altera_peso,
               CAST(COALESCE(p.peso_prd, 0) AS SIGNED) AS peso_prd,
               p.prd_img,
               CAST(COALESCE(p.prd_show_img, 1) AS SIGNED) AS prd_show_img,
               COALESCE(cfg.tipo_produto, 'padrao') AS tipo_produto,
               CAST(COALESCE(cfg.max_sabores, 1) AS SIGNED) AS max_sabores,
               COALESCE(cfg.regra_preco_sabores, 'maior') AS regra_preco_sabores,
               CAST(COALESCE(cfg.qtd_step, 1) AS SIGNED) AS qtd_step,
               CAST(COALESCE(cfg.qtd_min, 1) AS SIGNED) AS qtd_min,
               COALESCE(cfg.unidade_label, '') AS unidade_label,
               CAST(COALESCE(cfg.exige_ponto_carne, 0) AS SIGNED) AS exige_ponto_carne,
               COALESCE(cfg.config_json, '') AS config_json
        FROM deliv_produtos AS p
        LEFT JOIN deliv_produtos_promo AS pr ON pr.prd_id = p.prd_id AND pr.cliente_id = p.cliente_id
        LEFT JOIN deliv_produtos_config AS cfg ON cfg.prd_id = p.prd_id AND cfg.cliente_id = p.cliente_id
        WHERE p.cliente_id = ? AND p.prd_disponivel = 1 AND p.visible = 1
        ORDER BY p.prd_descr ASC
        "#,
    )
    .bind(store.id)
    .fetch_all(&state.db)
    .await?;

    let addon_links = sqlx::query_as::<_, ProductAddonLink>(
        r#"
        SELECT p.prd_id, a.adc_id, a.adc_descr, CAST(a.adc_valor AS SIGNED) AS adc_valor
        FROM deliv_adc_prd AS p
        JOIN deliv_adicionais AS a ON a.adc_id = p.prd_adc_id AND a.cliente_id = p.cliente_id
        WHERE p.cliente_id = ? AND a.adc_is_ativo = 1
        ORDER BY a.adc_descr ASC
        "#,
    )
    .bind(store.id)
    .fetch_all(&state.db)
    .await?;

    let all_active_addons = sqlx::query_as::<_, PublicAddonDto>(
        "SELECT adc_id, adc_descr, CAST(adc_valor AS SIGNED) AS adc_valor FROM deliv_adicionais WHERE cliente_id = ? AND adc_is_ativo = 1",
    )
    .bind(store.id)
    .fetch_all(&state.db)
    .await?;

    let group_rows = sqlx::query_as::<_, PublicGroupRow>(
        "SELECT grp_id, grp_titulo, adc_id, CAST(COALESCE(isQtd, 0) AS SIGNED) AS isQtd, CAST(COALESCE(minQtd, 0) AS SIGNED) AS minQtd FROM deliv_grupos WHERE cliente_id = ?",
    )
    .bind(store.id)
    .fetch_all(&state.db)
    .await?;

    let prd_group_links: Vec<(i32, i32)> = sqlx::query_as(
        "SELECT prd_id, grp_id FROM deliv_grp_produtos WHERE cliente_id = ?",
    )
    .bind(store.id)
    .fetch_all(&state.db)
    .await?;

    let products = product_rows
        .into_iter()
        .map(|p| {
            let addons = addon_links
                .iter()
                .filter(|l| l.prd_id == p.prd_id)
                .map(|l| PublicAddonDto {
                    adc_id: l.adc_id,
                    adc_descr: l.adc_descr.clone(),
                    adc_valor: l.adc_valor,
                })
                .collect();

            let groups = prd_group_links
                .iter()
                .filter(|(pid, _)| *pid == p.prd_id)
                .filter_map(|(_, gid)| group_rows.iter().find(|g| g.grp_id == *gid))
                .map(|g| {
                    let ids: Vec<i32> = g
                        .adc_id
                        .as_deref()
                        .unwrap_or("")
                        .split(',')
                        .filter_map(|s| s.trim().parse::<i32>().ok())
                        .collect();
                    let grp_addons = all_active_addons
                        .iter()
                        .filter(|a| ids.contains(&a.adc_id))
                        .cloned()
                        .collect();
                    PublicGroupDto {
                        grp_id: g.grp_id,
                        grp_titulo: g.grp_titulo.clone(),
                        is_qtd: g.is_qtd,
                        min_qtd: g.min_qtd,
                        addons: grp_addons,
                    }
                })
                .collect();

            PublicProductDto {
                prd_id: p.prd_id,
                prd_codigo: p.prd_codigo,
                prd_descr: p.prd_descr,
                prd_obs: p.prd_obs.unwrap_or_default(),
                prd_preco: p.prd_preco,
                prd_preco_promo: if p.prd_preco_promo > 0 && p.prd_preco_promo < p.prd_preco {
                    p.prd_preco_promo
                } else {
                    0
                },
                prd_apartir: p.prd_apartir,
                prd_categoria: p.prd_categoria,
                prd_sub: p.prd_sub,
                prd_adc_limit: p.prd_adc_limit,
                prd_adc_mult: p.prd_adc_mult,
                altera_peso: p.altera_peso,
                peso_prd: p.peso_prd,
                prd_img: if p.prd_show_img == 0 {
                    String::new()
                } else {
                    p.prd_img.unwrap_or_default()
                },
                addons,
                groups,
                tipo_produto: p.tipo_produto,
                max_sabores: p.max_sabores,
                regra_preco_sabores: p.regra_preco_sabores,
                qtd_step: p.qtd_step,
                qtd_min: p.qtd_min,
                unidade_label: p.unidade_label,
                exige_ponto_carne: p.exige_ponto_carne,
                config_json: p.config_json,
            }
        })
        .collect();

    let endereco_completo = [
        store.endereco.as_deref().unwrap_or(""),
        store.numero.as_deref().unwrap_or(""),
        store.bairro.as_deref().unwrap_or(""),
        store.cidade.as_deref().unwrap_or(""),
    ]
    .iter()
    .filter(|s| !s.is_empty())
    .copied()
    .collect::<Vec<_>>()
    .join(", ");

    let sellers = sqlx::query_as::<_, PublicSellerDto>(
        "SELECT vend_id, vend_nome FROM deliv_vendedor WHERE vend_cliente_id = ? AND vend_ativo = 1 ORDER BY vend_nome ASC",
    )
    .bind(store.id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let km_ranges = sqlx::query_as::<_, PublicKmRangeDto>(
        r#"
        SELECT CAST(km_min AS DOUBLE) AS km_min,
               CAST(km_max AS DOUBLE) AS km_max,
               CAST(valor AS SIGNED) AS valor_cents,
               CAST(COALESCE(gratis_acima, 0) AS SIGNED) AS gratis_acima_cents
        FROM deliv_frete_faixas
        WHERE cliente_id = ? AND status = 1
        ORDER BY km_min ASC
        "#,
    )
    .bind(store.id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let areas = sqlx::query_as::<_, PublicAreaDto>(
        r#"
        SELECT id, nome, tipo, coordenadas,
               CAST(valor_entrega AS SIGNED) AS valor_cents,
               CAST(COALESCE(raio, 0) AS DOUBLE) AS raio
        FROM deliv_areas_entrega
        WHERE cliente_id = ? AND status = 1
        ORDER BY valor_entrega ASC, raio ASC, nome ASC
        "#,
    )
    .bind(store.id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let theme = crate::routes::cadastros::load_storefront_theme(&state.db, store.id).await;
    let loyalty =
        crate::routes::reports_settings::get_loyalty_config_for_client(&state.db, store.id).await;
    let combos = crate::routes::menu::load_combos_for_client(&state.db, store.id, true).await;

    let raw_coupons = sqlx::query_as::<_, PublicCouponRow>(
        r#"
        SELECT cupom_codigo,
               CAST(cupom_desconto AS SIGNED) AS cupom_desconto,
               cupom_data_ate
        FROM deliv_cupom
        WHERE cupom_cliente_id = ?
          AND (cupom_data_ate IS NULL OR cupom_data_ate >= CURDATE())
        ORDER BY cupom_desconto DESC, cupom_codigo ASC
        LIMIT 12
        "#,
    )
    .bind(store.id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let coupons: Vec<PublicCouponDto> = raw_coupons
        .into_iter()
        .map(|c| PublicCouponDto {
            cupom_codigo: c.cupom_codigo,
            percent_bps: c.cupom_desconto,
            valid_until: c.cupom_data_ate.map(|d| d.format("%d/%m/%Y").to_string()),
        })
        .collect();

    let pay_row: Option<(i32, i32, i32, Option<String>, Option<String>)> = sqlx::query_as(
        r#"
        SELECT CAST(aceita_pix AS SIGNED),
               CAST(aceita_cartao AS SIGNED),
               CAST(aceita_dinheiro AS SIGNED),
               chave_pix,
               nome_beneficiario
        FROM deliv_config_pagamentos
        WHERE cliente_id = ?
        LIMIT 1
        "#,
    )
    .bind(store.id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let delivery_pay_row: Option<(i32, Option<String>, Option<String>)> = sqlx::query_as(
        r#"
        SELECT CAST(COALESCE(enable_picpay, 0) AS SIGNED),
               picpay,
               formas_pagamento
        FROM deliv_dados_entrega
        WHERE de_cliente_id = ?
        LIMIT 1
        "#,
    )
    .bind(store.id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let (aceita_pix, aceita_cartao, aceita_dinheiro, chave_pix, nome_beneficiario) = match pay_row {
        Some((p, c, d, ch, nm)) => (
            p == 1,
            c == 1,
            d == 1,
            ch.unwrap_or_default(),
            nm.unwrap_or_default(),
        ),
        None => (true, true, true, String::new(), String::new()),
    };

    let (enable_picpay, picpay, formas_pagamento) = match delivery_pay_row {
        Some((ep, pp, fp)) => {
            let parsed = fp
                .as_deref()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .unwrap_or_else(|| serde_json::json!({}));
            (ep == 1, pp.unwrap_or_default(), parsed)
        }
        None => (false, String::new(), serde_json::json!({})),
    };

    let gateway =
        crate::routes::payment_gateway::load_public_gateway_summary(&state.db, store.id).await;

    let payments = PublicPaymentConfigDto {
        aceita_pix,
        aceita_cartao,
        aceita_dinheiro,
        chave_pix,
        nome_beneficiario,
        enable_picpay,
        picpay,
        formas_pagamento,
        gateway,
    };

    let rating_summary =
        crate::routes::engagement::get_store_rating_summary(&state.db, store.id).await;

    Ok(Json(StorefrontResponse {
        store: StoreInfo {
            id: store.id,
            nome: store.nome,
            sigla: store.sigla,
            whatsapp: store.whatsapp.unwrap_or_default(),
            endereco_completo,
            logo: store.logo.unwrap_or_default(),
            bkg: store.bkg.unwrap_or_default(),
            desc_landpage: store.desc_landpage.unwrap_or_default(),
            tempo_balcao: store.tempo_balcao.unwrap_or_else(|| "20-30 min".into()),
            tempo_entrega: store.tempo_entrega.unwrap_or_else(|| "35-50 min".into()),
            enable_balcao: store.enable_balcao.unwrap_or(1) == 1,
            enable_entrega: store.enable_entrega.unwrap_or(1) == 1,
            enable_uber: store.enable_uber.unwrap_or(0) != 0,
            enable_agendamento: store.enable_agendamento.unwrap_or(0) != 0,
            pedido_minimo_valor_cents: store.pedido_minimo_valor_cents.unwrap_or(0).max(0),
            pedido_minimo_qtd: store.pedido_minimo_qtd.unwrap_or(0).max(0),
            default_fee_cents: store.valor_distancia.unwrap_or(600),
            tipo_frete: store.tipo_frete.unwrap_or_else(|| "bairro".into()),
            taxa_fixa_cents: store.taxa_fixa.unwrap_or(0),
            frete_gratis_acima_cents: store.frete_gratis_acima.unwrap_or(0),
            distancia_max_km: store.distancia.unwrap_or(12),
            cidade: store.cidade.unwrap_or_else(|| "Fortaleza".into()),
            estado: store.estado.unwrap_or_else(|| "CE".into()),
            lat: store.lat.unwrap_or_default(),
            lng: store.lng.unwrap_or_default(),
            segmento: store.segmento.unwrap_or_else(|| "misto".into()),
        },
        is_open,
        business_hours,
        next_open_label,
        today_hours_label,
        sellers,
        neighborhoods,
        km_ranges,
        areas,
        categories,
        products,
        combos,
        coupons,
        theme,
        loyalty,
        payments,
        gifts: crate::routes::engagement::list_active_gifts(&state.db, store.id).await,
        rating_avg: rating_summary.0,
        rating_count: rating_summary.1,
    }))
}

#[derive(Deserialize)]
struct ValidateCouponRequest {
    cupom: String,
    subtotal_cents: i32,
}

#[derive(FromRow)]
struct PublicCouponRow {
    cupom_codigo: String,
    cupom_desconto: i32,
    cupom_data_ate: Option<chrono::NaiveDate>,
}

async fn validate_public_coupon(
    State(state): State<AppState>,
    Path(sigla): Path<String>,
    Json(payload): Json<ValidateCouponRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let code = payload.cupom.trim().to_uppercase();
    if code.is_empty() {
        return Err(AppError::BadRequest("Informe o código do cupom".into()));
    }

    let store_id: i32 = sqlx::query_scalar(
        "SELECT id FROM deliv_cliente WHERE sigla = ? AND ativo = 1 LIMIT 1",
    )
    .bind(sigla.trim())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Loja não encontrada".into()))?;

    let c = sqlx::query_as::<_, PublicCouponRow>(
        "SELECT cupom_codigo, CAST(cupom_desconto AS SIGNED) AS cupom_desconto, cupom_data_ate FROM deliv_cupom WHERE cupom_cliente_id = ? AND UPPER(cupom_codigo) = ? LIMIT 1",
    )
    .bind(store_id)
    .bind(&code)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::BadRequest("Cupom inválido ou não encontrado".into()))?;

    let today = Local::now().date_naive();
    if let Some(exp) = c.cupom_data_ate {
        if today > exp {
            return Err(AppError::BadRequest(format!(
                "Cupom expirado em {}",
                exp.format("%d/%m/%Y")
            )));
        }
    }

    let discount_cents =
        ((payload.subtotal_cents.max(0) as f64) * (c.cupom_desconto as f64) / 10000.0).round()
            as i32;

    Ok(Json(json!({
        "valid": true,
        "cupom": c.cupom_codigo,
        "percent_bps": c.cupom_desconto,
        "desconto_cents": discount_cents,
        "valid_until": c.cupom_data_ate.map(|d| d.format("%d/%m/%Y").to_string())
    })))
}

#[derive(Deserialize)]
struct PlaceOrderRequest {
    customer_name: String,
    customer_phone: String,
    tipo_entrega: String, // "entrega" | "balcao"
    meio_pagamento: String,
    troco: Option<String>,
    cupom: Option<String>,
    bairro_id: Option<i32>,
    endereco: Option<String>,
    numero: Option<String>,
    bairro: Option<String>,
    complemento: Option<String>,
    ponto_referencia: Option<String>,
    attendant_name: Option<String>,
    payment_registered: Option<bool>,
    status_inicial: Option<i32>,
    origem: Option<String>,
    mesa: Option<String>,
    distancia_km: Option<f64>,
    area_id: Option<i32>,
    customer_lat: Option<String>,
    customer_lng: Option<String>,
    use_loyalty_points: Option<bool>,
    customer_session_token: Option<String>,
    retirada_nome: Option<String>,
    retirada_telefone: Option<String>,
    agendamento_data: Option<String>,
    agendamento_hora: Option<String>,
    items: Vec<OrderItemInput>,
}

#[derive(Deserialize)]
struct ComboChoiceInput {
    group_id: String,
    #[serde(default)]
    option_name: String,
    #[serde(default)]
    prd_id: i32,
    #[serde(default = "default_choice_qtd")]
    qtd: i32,
}

fn default_choice_qtd() -> i32 {
    1
}

#[derive(Deserialize)]
struct OrderItemInput {
    #[serde(default)]
    prd_id: i32,
    combo_id: Option<i32>,
    qtd: i32,
    obs: Option<String>,
    addon_ids: Option<Vec<i32>>,
    flavor_prd_ids: Option<Vec<i32>>,
    size_label: Option<String>,
    combo_choices: Option<Vec<ComboChoiceInput>>,
}

#[derive(Serialize)]
struct PlaceOrderResponse {
    pedido_num: i32,
    pedido_sequencial: i32,
    rastreio: String,
    total_cents: i32,
    frete_cents: i32,
    merged: bool,
    rodada: i32,
    loyalty_points_earned: i32,
    loyalty_points_redeemed: i32,
    loyalty_discount_cents: i32,
}

async fn place_order(
    State(state): State<AppState>,
    Path(sigla): Path<String>,
    Json(payload): Json<PlaceOrderRequest>,
) -> ApiResult<Json<PlaceOrderResponse>> {
    if payload.items.is_empty() {
        return Err(AppError::BadRequest("Carrinho vazio".into()));
    }
    let mesa_clean = payload
        .mesa
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    let is_mesa = payload.tipo_entrega == "mesa" || !mesa_clean.is_empty();
    let is_balcao = payload.tipo_entrega == "balcao" || is_mesa;
    let is_totem = payload.origem.as_deref() == Some("totem");
    let is_internal_balcao = payload.origem.as_deref() == Some("balcao")
        || !payload
            .attendant_name
            .as_deref()
            .unwrap_or("")
            .trim()
            .is_empty();
    let effective_tipo_entrega = if is_mesa {
        "mesa".to_string()
    } else {
        payload.tipo_entrega.clone()
    };
    let phone: String = payload
        .customer_phone
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    let cname_trimmed = payload.customer_name.trim();
    let retirada_nome_clean = payload
        .retirada_nome
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    let retirada_tel_raw = payload
        .retirada_telefone
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    let retirada_tel_digits: String = retirada_tel_raw
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();

    let effective_name = if cname_trimmed.is_empty() && is_mesa {
        format!("Mesa {}", mesa_clean)
    } else if cname_trimmed.is_empty() && is_balcao && is_internal_balcao {
        "Consumidor Balcão".to_string()
    } else {
        cname_trimmed.to_string()
    };
    if !is_balcao && (phone.len() < 8 || effective_name.is_empty()) {
        return Err(AppError::BadRequest("Informe nome e telefone válidos".into()));
    }
    if !is_mesa && !is_internal_balcao && !is_totem && payload.tipo_entrega == "balcao" {
        if effective_name.is_empty() || phone.len() < 8 {
            return Err(AppError::BadRequest(
                "Para retirada no balcão, informe seu nome completo e telefone válidos.".into(),
            ));
        }
        if retirada_nome_clean.is_empty() || retirada_tel_digits.len() < 8 {
            return Err(AppError::BadRequest(
                "Para retirada no balcão, informe obrigatoriamente o nome completo e o telefone de quem vai retirar o pedido.".into(),
            ));
        }
    }
    if is_totem && effective_name.is_empty() {
        return Err(AppError::BadRequest(
            "Informe seu nome para chamarmos sua senha no Totem.".into(),
        ));
    }

    let store_id: i32 = sqlx::query_scalar("SELECT id FROM deliv_cliente WHERE sigla = ? AND ativo = 1 LIMIT 1")
        .bind(sigla.trim())
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("Loja não encontrada".into()))?;

    // Enforce business hours on public customer orders (unless scheduling is enabled & used)
    if !is_mesa && !is_internal_balcao {
        let func_row: Option<(Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT func_dias, func_hora FROM deliv_funcionamento WHERE func_cliente_id = ? LIMIT 1",
        )
        .bind(store_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
        let (f_dias, f_hora) = func_row.unwrap_or((None, None));
        let store_open_now = check_is_open(f_dias.as_deref(), f_hora.as_deref());
        if !store_open_now {
            let has_schedule = !payload
                .agendamento_data
                .as_deref()
                .unwrap_or("")
                .trim()
                .is_empty()
                && !payload
                    .agendamento_hora
                    .as_deref()
                    .unwrap_or("")
                    .trim()
                    .is_empty();
            let sched_allowed: i32 = sqlx::query_scalar(
                "SELECT CAST(COALESCE(enable_agendamento, 0) AS SIGNED) FROM deliv_dados_entrega WHERE de_cliente_id = ? LIMIT 1",
            )
            .bind(store_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
            .unwrap_or(0);
            if !(has_schedule && sched_allowed != 0) {
                let (_, next_open, _) =
                    build_business_hours_summary(f_dias.as_deref(), f_hora.as_deref());
                let msg = match next_open {
                    Some(lbl) => format!("A loja está fechada no momento. {lbl}."),
                    None => "A loja está fechada no momento.".to_string(),
                };
                return Err(AppError::BadRequest(msg));
            }
        }
    }

    // Validação de agendamento de pedido (data + hora futuras)
    let agend_data_clean = payload
        .agendamento_data
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    let agend_hora_clean = payload
        .agendamento_hora
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    let is_agendado = !agend_data_clean.is_empty() || !agend_hora_clean.is_empty();
    let mut agendamento_label = String::new();
    if is_agendado {
        if is_mesa {
            return Err(AppError::BadRequest(
                "Pedidos na mesa não podem ser agendados.".into(),
            ));
        }
        let store_allows_sched: i32 = sqlx::query_scalar(
            "SELECT CAST(COALESCE(enable_agendamento, 0) AS SIGNED) FROM deliv_dados_entrega WHERE de_cliente_id = ? LIMIT 1",
        )
        .bind(store_id)
        .fetch_optional(&state.db)
        .await?
        .unwrap_or(0);
        if store_allows_sched == 0 {
            return Err(AppError::BadRequest(
                "Esta loja não está aceitando pedidos agendados no momento.".into(),
            ));
        }
        if agend_data_clean.is_empty() || agend_hora_clean.is_empty() {
            return Err(AppError::BadRequest(
                "Informe a data e o horário para agendar o pedido.".into(),
            ));
        }
        let dt_str = format!("{} {}", agend_data_clean, agend_hora_clean);
        let parsed_dt = NaiveDateTime::parse_from_str(&dt_str, "%Y-%m-%d %H:%M")
            .map_err(|_| AppError::BadRequest("Data ou horário de agendamento inválido.".into()))?;
        let now_local = Local::now().naive_local();
        if parsed_dt < now_local + chrono::Duration::minutes(10) {
            return Err(AppError::BadRequest(
                "Escolha um horário de agendamento no futuro (pelo menos 15 minutos à frente).".into(),
            ));
        }
        if parsed_dt > now_local + chrono::Duration::days(30) {
            return Err(AppError::BadRequest(
                "O agendamento pode ser feito com até 30 dias de antecedência.".into(),
            ));
        }
        agendamento_label = parsed_dt.format("%d/%m/%Y às %H:%M").to_string();
    }

    // Validate products & compute subtotal server-side first (needed for frete_gratis_acima)
    let mut subtotal_cents: i32 = 0;
    let mut legacy_items: Vec<Value> = Vec::new();

    for item in &payload.items {
        if item.qtd <= 0 {
            continue;
        }
        if let Some(cid) = item.combo_id {
            crate::routes::menu::ensure_combos_tables(&state.db).await;
            let all_combos =
                crate::routes::menu::load_combos_for_client(&state.db, store_id, true).await;
            let combo = all_combos
                .into_iter()
                .find(|c| c.id == cid)
                .ok_or_else(|| AppError::BadRequest(format!("Combo {} não encontrado", cid)))?;

            let mut extra_unit_cents = 0i32;
            let mut choice_parts: Vec<String> = Vec::new();
            let incoming_choices = item.combo_choices.as_deref().unwrap_or(&[]);

            for grp in &combo.groups {
                let mut grp_count = 0i32;
                let mut picked_entries: Vec<(String, i32)> = Vec::new();
                let step = grp.step_qtd.max(1);
                for ch in incoming_choices.iter().filter(|c| c.group_id == grp.id && c.qtd > 0) {
                    if let Some(opt) = grp.options.iter().find(|o| {
                        (ch.prd_id > 0 && o.prd_id == ch.prd_id && (ch.option_name.is_empty() || o.nome.eq_ignore_ascii_case(ch.option_name.trim())))
                            || (!ch.option_name.is_empty()
                                && o.nome.eq_ignore_ascii_case(ch.option_name.trim()))
                    }) {
                        let q = if grp.allow_repeat || step > 1 { ch.qtd } else { 1 };
                        if opt.max_qtd > 0 && q > opt.max_qtd {
                            return Err(AppError::BadRequest(format!(
                                "No combo '{}', '{}' permite no máximo {} em '{}'.",
                                combo.nome, opt.nome, opt.max_qtd, grp.titulo
                            )));
                        }
                        grp_count += q;
                        extra_unit_cents += if step > 1 {
                            (opt.extra_cents * q + step / 2) / step
                        } else {
                            opt.extra_cents * q
                        };
                        picked_entries.push((opt.nome.clone(), q));
                    }
                }
                if grp.max_qtd > 0 && grp_count > grp.max_qtd {
                    return Err(AppError::BadRequest(format!(
                        "No combo '{}', selecione no máximo {} {} em '{}'.",
                        combo.nome,
                        grp.max_qtd,
                        if grp.unit_label.is_empty() { "opção(ões)" } else { &grp.unit_label },
                        grp.titulo
                    )));
                }
                if grp_count < grp.min_qtd {
                    return Err(AppError::BadRequest(format!(
                        "No combo '{}', selecione pelo menos {} {} em '{}'.",
                        combo.nome,
                        grp.min_qtd,
                        if grp.unit_label.is_empty() { "opção(ões)" } else { &grp.unit_label },
                        grp.titulo
                    )));
                }
                if !picked_entries.is_empty() {
                    if grp.fraction_mode && picked_entries.len() > 1 {
                        let frac = format!("1/{}", picked_entries.len());
                        let formatted = picked_entries
                            .into_iter()
                            .map(|(nm, _)| format!("{} {}", frac, nm))
                            .collect::<Vec<_>>()
                            .join(" + ");
                        choice_parts.push(format!("{}: {}", grp.titulo, formatted));
                    } else {
                        let unit = grp.unit_label.trim();
                        let formatted = picked_entries
                            .into_iter()
                            .map(|(nm, q)| {
                                if !unit.is_empty() && (q > 1 || step > 1) {
                                    format!("{} {} {}", q, unit, nm)
                                } else if q > 1 {
                                    format!("{}x {}", q, nm)
                                } else {
                                    nm
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(", ");
                        choice_parts.push(format!("{}: {}", grp.titulo, formatted));
                    }
                }
            }

            let unit_combo_cents = combo.preco_cents + extra_unit_cents;
            subtotal_cents += unit_combo_cents * item.qtd;

            let fixed_summary = combo
                .items
                .iter()
                .map(|ci| format!("{}x {}", ci.qtd, ci.prd_descr))
                .collect::<Vec<_>>()
                .join(" + ");
            let mut obs_sections: Vec<String> = Vec::new();
            if !fixed_summary.is_empty() {
                obs_sections.push(format!("Fixos: {}", fixed_summary));
            }
            obs_sections.extend(choice_parts);
            let user_obs = item.obs.as_deref().unwrap_or("").trim();
            if !user_obs.is_empty() {
                obs_sections.push(format!("Obs: {}", user_obs));
            }
            let final_obs = obs_sections.join(" | ");

            legacy_items.push(json!({
                "prd_id": -cid,
                "cat_id": combo.categoria_id,
                "prd_cod": 0,
                "prd_descr": format!("Combo: {}", combo.nome),
                "prd_qtd": item.qtd,
                "prd_valor": unit_combo_cents,
                "prd_obs": final_obs,
                "grupos": [],
                "adicionais": [],
            }));
            continue;
        }

        crate::routes::menu::ensure_product_promo_table(&state.db).await;
        crate::routes::menu::ensure_product_config_table(&state.db).await;
        let (prd_id, prd_codigo, prd_descr, base_preco, promo_preco, prd_categoria, max_sabores, regra_preco_sabores, qtd_step, qtd_min, prd_config_json): (i32, i32, String, i32, i32, i32, i32, String, i32, i32, String) = sqlx::query_as(
            r#"
            SELECT p.prd_id,
                   CAST(p.prd_codigo AS SIGNED),
                   p.prd_descr,
                   CAST(p.prd_preco AS SIGNED),
                   CAST(COALESCE(pr.preco_promo_cents, 0) AS SIGNED),
                   CAST(COALESCE(p.prd_categoria, 0) AS SIGNED),
                   CAST(COALESCE(cfg.max_sabores, 1) AS SIGNED),
                   COALESCE(cfg.regra_preco_sabores, 'maior'),
                   CAST(COALESCE(cfg.qtd_step, 1) AS SIGNED),
                   CAST(COALESCE(cfg.qtd_min, 1) AS SIGNED),
                   COALESCE(cfg.config_json, '')
            FROM deliv_produtos AS p
            LEFT JOIN deliv_produtos_promo AS pr ON pr.prd_id = p.prd_id AND pr.cliente_id = p.cliente_id
            LEFT JOIN deliv_produtos_config AS cfg ON cfg.prd_id = p.prd_id AND cfg.cliente_id = p.cliente_id
            WHERE p.prd_id = ? AND p.cliente_id = ? AND p.visible = 1
            LIMIT 1
            "#,
        )
        .bind(item.prd_id)
        .bind(store_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::BadRequest(format!("Produto {} não encontrado", item.prd_id)))?;

        let step = qtd_step.max(1);
        let min_q = qtd_min.max(step);
        if item.qtd < min_q || item.qtd % step != 0 {
            return Err(AppError::BadRequest(format!(
                "'{}' exige quantidade mínima de {} e múltiplos de {}.",
                prd_descr, min_q, step
            )));
        }

        let mut prd_preco = if promo_preco > 0 && promo_preco < base_preco {
            promo_preco
        } else {
            base_preco
        };
        let mut final_descr = prd_descr.clone();

        // Preço específico por tamanho (size_variants em config_json: ex. 350ml = R$ 6, 600ml = R$ 9, 2 Litros = R$ 14)
        if let Some(ref sz_label) = item.size_label {
            let clean_sz = sz_label.trim();
            if !clean_sz.is_empty() && !prd_config_json.is_empty() {
                if let Ok(cfg_val) = serde_json::from_str::<Value>(&prd_config_json) {
                    if let Some(arr) = cfg_val.get("size_variants").and_then(|v| v.as_array()) {
                        if let Some(matched) = arr.iter().find(|v| {
                            v.get("label")
                                .and_then(|l| l.as_str())
                                .map(|l| l.trim().eq_ignore_ascii_case(clean_sz))
                                .unwrap_or(false)
                        }) {
                            let v_price = matched
                                .get("price_cents")
                                .and_then(|p| p.as_i64())
                                .unwrap_or(0) as i32;
                            if v_price > 0 {
                                prd_preco = v_price;
                            }
                            final_descr = format!("{} ({})", prd_descr, clean_sz);
                        }
                    }
                }
            }
        }

        // Suporte a múltiplos sabores (ex.: Pizza 1/2 Calabresa + 1/2 Frango)
        if let Some(ref fids) = item.flavor_prd_ids {
            let mut extra_ids: Vec<i32> = fids
                .iter()
                .copied()
                .filter(|&fid| fid > 0 && fid != prd_id)
                .collect();
            extra_ids.dedup();
            let allowed_extra = (max_sabores.max(1) - 1) as usize;
            extra_ids.truncate(allowed_extra);

            if !extra_ids.is_empty() {
                let mut prices = vec![prd_preco];
                let mut names = vec![prd_descr.clone()];
                for fid in extra_ids {
                    let frow: Option<(String, i32, i32)> = sqlx::query_as(
                        "SELECT p.prd_descr, CAST(p.prd_preco AS SIGNED), CAST(COALESCE(pr.preco_promo_cents, 0) AS SIGNED) FROM deliv_produtos AS p LEFT JOIN deliv_produtos_promo AS pr ON pr.prd_id = p.prd_id AND pr.cliente_id = p.cliente_id WHERE p.prd_id = ? AND p.cliente_id = ? AND p.visible = 1 LIMIT 1",
                    )
                    .bind(fid)
                    .bind(store_id)
                    .fetch_optional(&state.db)
                    .await?;
                    if let Some((fname, fbase, fpromo)) = frow {
                        let fprice = if fpromo > 0 && fpromo < fbase { fpromo } else { fbase };
                        prices.push(fprice);
                        names.push(fname);
                    }
                }
                if names.len() > 1 {
                    let n = names.len();
                    prd_preco = if regra_preco_sabores == "media" {
                        let sum: i64 = prices.iter().map(|&x| x as i64).sum();
                        ((sum as f64) / (n as f64)).round() as i32
                    } else {
                        prices.into_iter().max().unwrap_or(prd_preco)
                    };
                    let frac = format!("1/{}", n);
                    final_descr = names
                        .into_iter()
                        .map(|nm| format!("{} {}", frac, nm))
                        .collect::<Vec<_>>()
                        .join(" + ");
                }
            }
        }

        let mut addons_json: Vec<Value> = Vec::new();
        let mut addons_unit_cents: i32 = 0;

        if let Some(aids) = &item.addon_ids {
            for &aid in aids {
                if let Some(adc) = sqlx::query_as::<_, PublicAddonDto>(
                    "SELECT adc_id, adc_descr, CAST(adc_valor AS SIGNED) AS adc_valor FROM deliv_adicionais WHERE adc_id = ? AND cliente_id = ? LIMIT 1",
                )
                .bind(aid)
                .bind(store_id)
                .fetch_optional(&state.db)
                .await?
                {
                    addons_unit_cents += adc.adc_valor;
                    addons_json.push(json!({
                        "adc_id": adc.adc_id,
                        "adc_descr": adc.adc_descr,
                        "adc_qtd": 1,
                        "adc_valor": adc.adc_valor,
                    }));
                }
            }
        }

        subtotal_cents += (prd_preco + addons_unit_cents) * item.qtd;

        legacy_items.push(json!({
            "prd_id": prd_id,
            "cat_id": prd_categoria,
            "prd_cod": prd_codigo,
            "prd_descr": final_descr,
            "prd_qtd": item.qtd,
            "prd_valor": prd_preco,
            "prd_obs": item.obs.clone().unwrap_or_default(),
            "grupos": [],
            "adicionais": addons_json,
        }));
    }

    if legacy_items.is_empty() {
        return Err(AppError::BadRequest("Nenhum item válido no pedido".into()));
    }

    // Validate & apply coupon server-side (real date + percentage check)
    let mut applied_cupom = String::new();
    let mut desconto_cents: i32 = 0;
    if let Some(raw_code) = payload.cupom.as_deref() {
        let code = raw_code.trim().to_uppercase();
        if !code.is_empty() {
            let c = sqlx::query_as::<_, PublicCouponRow>(
                "SELECT cupom_codigo, CAST(cupom_desconto AS SIGNED) AS cupom_desconto, cupom_data_ate FROM deliv_cupom WHERE cupom_cliente_id = ? AND UPPER(cupom_codigo) = ? LIMIT 1",
            )
            .bind(store_id)
            .bind(&code)
            .fetch_optional(&state.db)
            .await?
            .ok_or_else(|| AppError::BadRequest("Cupom inválido".into()))?;

            let today = Local::now().date_naive();
            if let Some(exp) = c.cupom_data_ate {
                if today > exp {
                    return Err(AppError::BadRequest(format!(
                        "Cupom expirado em {}",
                        exp.format("%d/%m/%Y")
                    )));
                }
            }
            applied_cupom = c.cupom_codigo;
            desconto_cents =
                ((subtotal_cents as f64) * (c.cupom_desconto as f64) / 10000.0).round() as i32;
        }
    }

    // Compute delivery fee honoring ALL 7 active tipo_frete rules + frete_gratis_acima
    let frete_cents: i32 = if effective_tipo_entrega == "entrega" {
        let cfg: Option<(Option<String>, i32, i32, i32)> = sqlx::query_as(
            "SELECT tipo_frete, CAST(COALESCE(taxa_fixa, 0) AS SIGNED), CAST(COALESCE(valor_distancia, 600) AS SIGNED), CAST(COALESCE(frete_gratis_acima, 0) AS SIGNED) FROM deliv_dados_entrega WHERE de_cliente_id = ? LIMIT 1",
        )
        .bind(store_id)
        .fetch_optional(&state.db)
        .await?;

        let (tipo_frete, taxa_fixa, valor_distancia, frete_gratis_acima) = match cfg {
            Some((tf, fix, vd, ga)) => (tf.unwrap_or_else(|| "bairro".into()), fix, vd, ga),
            None => ("bairro".into(), 0, 600, 0),
        };

        let free_by_threshold = frete_gratis_acima > 0 && subtotal_cents >= frete_gratis_acima;

        if free_by_threshold {
            0
        } else {
            match tipo_frete.as_str() {
                "gratis" | "combinar" => 0,
                "fixa" | "taxa_fixa" => taxa_fixa.max(0),
                "distancia" => valor_distancia.max(0),
                "faixas_km" => {
                    let km = payload.distancia_km.unwrap_or(1.0).max(0.0);
                    let tier: Option<(i32, i32)> = sqlx::query_as(
                        "SELECT CAST(valor AS SIGNED), CAST(COALESCE(gratis_acima, 0) AS SIGNED) FROM deliv_frete_faixas WHERE cliente_id = ? AND status = 1 AND ? >= km_min AND ? <= km_max ORDER BY km_min ASC LIMIT 1",
                    )
                    .bind(store_id)
                    .bind(km)
                    .bind(km)
                    .fetch_optional(&state.db)
                    .await?;

                    if let Some((val, tier_free)) = tier {
                        if tier_free > 0 && subtotal_cents >= tier_free {
                            0
                        } else {
                            val.max(0)
                        }
                    } else {
                        valor_distancia.max(0)
                    }
                }
                "areas" => {
                    let area_fee: Option<i32> = if let Some(aid) = payload.area_id {
                        sqlx::query_scalar(
                            "SELECT CAST(valor_entrega AS SIGNED) FROM deliv_areas_entrega WHERE id = ? AND cliente_id = ? AND status = 1 LIMIT 1",
                        )
                        .bind(aid)
                        .bind(store_id)
                        .fetch_optional(&state.db)
                        .await
                        .unwrap_or(None)
                    } else {
                        sqlx::query_scalar(
                            "SELECT CAST(valor_entrega AS SIGNED) FROM deliv_areas_entrega WHERE cliente_id = ? AND status = 1 ORDER BY valor_entrega ASC LIMIT 1",
                        )
                        .bind(store_id)
                        .fetch_optional(&state.db)
                        .await
                        .unwrap_or(None)
                    };
                    area_fee.unwrap_or(valor_distancia).max(0)
                }
                _ => {
                    // "bairro": tenta por bairro_id e também por nome do bairro (case-insensitive)
                    let by_id = if let Some(bid) = payload.bairro_id {
                        sqlx::query_scalar::<_, i32>(
                            "SELECT CAST(valor AS SIGNED) FROM deliv_entrega_bairro WHERE cliente_id = ? AND bairro_id = ? LIMIT 1",
                        )
                        .bind(store_id)
                        .bind(bid)
                        .fetch_optional(&state.db)
                        .await?
                    } else {
                        None
                    };
                    if let Some(v) = by_id {
                        v
                    } else if let Some(bname) = payload.bairro.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                        sqlx::query_scalar::<_, i32>(
                            r#"
                            SELECT CAST(de.valor AS SIGNED)
                            FROM deliv_entrega_bairro AS de
                            JOIN deliv_bairros AS db ON db.id = de.bairro_id
                            WHERE de.cliente_id = ? AND LOWER(TRIM(db.bairro)) = LOWER(TRIM(?))
                            LIMIT 1
                            "#,
                        )
                        .bind(store_id)
                        .bind(bname)
                        .fetch_optional(&state.db)
                        .await?
                        .unwrap_or(valor_distancia)
                    } else {
                        valor_distancia
                    }
                }
            }
        }
    } else {
        0
    };

    // Requisitos mínimos de pedido (valor mínimo R$ e quantidade mínima de itens)
    if !is_mesa {
        let min_cfg: Option<(i32, i32)> = sqlx::query_as(
            "SELECT CAST(ROUND(COALESCE(pedido_minimo_valor, 0) * 100) AS SIGNED), CAST(COALESCE(pedido_minimo_qtd, 0) AS SIGNED) FROM deliv_dados_entrega WHERE de_cliente_id = ? LIMIT 1",
        )
        .bind(store_id)
        .fetch_optional(&state.db)
        .await
        .unwrap_or(None);

        if let Some((min_val_cents, min_qtd)) = min_cfg {
            if min_val_cents > 0 && subtotal_cents < min_val_cents {
                let reais = (min_val_cents as f64) / 100.0;
                return Err(AppError::BadRequest(format!(
                    "O valor mínimo de pedido desta loja é R$ {:.2}.",
                    reais
                )));
            }
            let total_qtd: i32 = payload.items.iter().map(|i| i.qtd.max(1)).sum();
            if min_qtd > 0 && total_qtd < min_qtd {
                return Err(AppError::BadRequest(format!(
                    "A quantidade mínima de pedido desta loja é de {} item(ns).",
                    min_qtd
                )));
            }
        }
    }

    // Fidelidade: valida criptograficamente a sessão do cliente logado
    let is_loyalty_logged_in = if let Some(tok) = payload
        .customer_session_token
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        if !phone.is_empty() && phone != "00000000000" {
            if let Some(u_row) = find_customer_by_digits(&state.db, store_id, &phone).await? {
                u_row
                    .senha_hash
                    .as_deref()
                    .map(|h| !h.trim().is_empty() && tok == customer_session_token(store_id, u_row.id, h))
                    .unwrap_or(false)
            } else {
                false
            }
        } else {
            false
        }
    } else {
        false
    };

    let mut loyalty_points_redeemed: i32 = 0;
    let mut loyalty_discount_cents: i32 = 0;
    if is_loyalty_logged_in
        && payload.use_loyalty_points.unwrap_or(false)
        && !phone.is_empty()
        && phone != "00000000000"
    {
        let lcfg = crate::routes::reports_settings::get_loyalty_config_for_client(&state.db, store_id).await;
        if lcfg.ativo && lcfg.pontos_min_resgate > 0 && lcfg.valor_desconto_cents > 0 {
            if let Some(u_row) = find_customer_by_digits(&state.db, store_id, &phone).await? {
                let bal = crate::routes::reports_settings::get_customer_loyalty_points(
                    &state.db, store_id, u_row.id,
                )
                .await;
                if bal >= lcfg.pontos_min_resgate {
                    let max_allowed = ((subtotal_cents as f64) * (lcfg.max_desconto_percent as f64) / 100.0).floor() as i32;
                    let discount = lcfg.valor_desconto_cents.min(max_allowed).min((subtotal_cents - desconto_cents).max(0));
                    if discount > 0 {
                        loyalty_points_redeemed = lcfg.pontos_min_resgate;
                        loyalty_discount_cents = discount;
                        desconto_cents += discount;
                        if applied_cupom.is_empty() {
                            applied_cupom = format!("PONTOS(-{}pts)", loyalty_points_redeemed);
                        } else {
                            applied_cupom = format!("{}+PONTOS", applied_cupom);
                        }
                    }
                }
            }
        }
    }

    let total_cents = (subtotal_cents - desconto_cents + frete_cents).max(0);
    let now_hhmm = Local::now().format("%H:%M").to_string();

    // Se for pedido de MESA e já houver comanda aberta para essa mesa, adiciona como nova rodada na mesma comanda!
    if is_mesa && !mesa_clean.is_empty() {
        let target_num = crate::routes::cadastros::extract_table_num_str(&mesa_clean);
        #[derive(FromRow)]
        struct ExistingMesaRow {
            pedido_num: i32,
            pedido_sequencial: i32,
            pedido: Option<String>,
            dados_entrega: Option<String>,
            nome_retirada: Option<String>,
            tipo_entrega: String,
            desconto: i32,
            rastreio: Option<String>,
        }
        let open_rows = sqlx::query_as::<_, ExistingMesaRow>(
            r#"
            SELECT pedido_num, pedido_sequencial, pedido, dados_entrega, nome_retirada,
                   tipo_entrega, CAST(COALESCE(desconto, 0) AS SIGNED) AS desconto, rastreio
            FROM deliv_pedidos
            WHERE cliente_id = ? AND status NOT IN (4, 5, 6)
              AND (tipo_entrega = 'mesa' OR dados_entrega LIKE '%"mesa"%')
            ORDER BY pedido_num ASC
            "#,
        )
        .bind(store_id)
        .fetch_all(&state.db)
        .await?;

        if let Some(existing) = open_rows.into_iter().find(|r| {
            crate::routes::cadastros::order_matches_table(
                r.dados_entrega.as_deref(),
                r.nome_retirada.as_deref(),
                &r.tipo_entrega,
                &target_num,
            )
        }) {
            let mut merged_items: Vec<Value> = existing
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

            for it in &mut legacy_items {
                if let Some(obj) = it.as_object_mut() {
                    obj.insert("rodada".into(), json!(next_rodada));
                    obj.insert("adicionado_em".into(), json!(now_hhmm));
                }
            }
            merged_items.extend(legacy_items);

            let new_desconto = existing.desconto + desconto_cents;
            let new_subtotal = crate::routes::cadastros::calc_items_subtotal_cents(&merged_items);
            let new_total = (new_subtotal - new_desconto).max(0);
            let pedido_json = serde_json::to_string(&merged_items)
                .map_err(|e| AppError::Internal(format!("Erro ao serializar itens: {e}")))?;

            let mut dados_val: Value = existing
                .dados_entrega
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_else(|| json!({ "origem": "mesa", "mesa": target_num }));
            if let Some(obj) = dados_val.as_object_mut() {
                obj.insert("rodadas".into(), json!(next_rodada));
                obj.insert("mesa".into(), json!(target_num));
                obj.insert("ultima_rodada_em".into(), json!(now_hhmm));
            }

            sqlx::query(
                "UPDATE deliv_pedidos SET pedido = ?, total = ?, desconto = ?, dados_entrega = ?, status = 1 WHERE pedido_num = ? AND cliente_id = ?",
            )
            .bind(&pedido_json)
            .bind(new_total)
            .bind(new_desconto)
            .bind(dados_val.to_string())
            .bind(existing.pedido_num)
            .bind(store_id)
            .execute(&state.db)
            .await?;

            let rastreio = existing
                .rastreio
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| md5_hex(&existing.pedido_num.to_string()));

            return Ok(Json(PlaceOrderResponse {
                pedido_num: existing.pedido_num,
                pedido_sequencial: existing.pedido_sequencial,
                rastreio,
                total_cents: new_total,
                frete_cents: 0,
                merged: true,
                rodada: next_rodada,
                loyalty_points_earned: 0,
                loyalty_points_redeemed: 0,
                loyalty_discount_cents: 0,
            }));
        }

        // Primeira rodada da mesa -> marca rodada = 1 e horário
        for it in &mut legacy_items {
            if let Some(obj) = it.as_object_mut() {
                obj.insert("rodada".into(), json!(1));
                obj.insert("adicionado_em".into(), json!(now_hhmm));
            }
        }
    }

    let mut tx = state.db.begin().await?;

    // Upsert customer in deliv_user
    let existing_user: Option<i32> = if !phone.is_empty() && phone != "00000000000" {
        sqlx::query_scalar(
            "SELECT id FROM deliv_user WHERE cliente_id = ? AND celular = ? AND COALESCE(isMesa, 0) = 0 LIMIT 1",
        )
        .bind(store_id)
        .bind(&phone)
        .fetch_optional(&mut *tx)
        .await?
    } else {
        sqlx::query_scalar(
            "SELECT id FROM deliv_user WHERE cliente_id = ? AND nome = ? AND COALESCE(isMesa, 0) = 0 LIMIT 1",
        )
        .bind(store_id)
        .bind(&effective_name)
        .fetch_optional(&mut *tx)
        .await?
    };

    let user_id = if let Some(uid) = existing_user {
        sqlx::query(
            "UPDATE deliv_user SET nome = ?, endereco = ?, numero = ?, bairro = ?, complemento = ?, data_ultima_compra = NOW() WHERE id = ?",
        )
        .bind(&effective_name)
        .bind(payload.endereco.as_deref().unwrap_or(""))
        .bind(payload.numero.as_deref().unwrap_or(""))
        .bind(payload.bairro.as_deref().unwrap_or(""))
        .bind(payload.complemento.as_deref().unwrap_or(""))
        .bind(uid)
        .execute(&mut *tx)
        .await?;
        uid
    } else {
        let res = sqlx::query(
            "INSERT INTO deliv_user (cliente_id, nome, celular, endereco, numero, bairro, complemento, data_ultima_compra) VALUES (?, ?, ?, ?, ?, ?, ?, NOW())",
        )
        .bind(store_id)
        .bind(&effective_name)
        .bind(&phone)
        .bind(payload.endereco.as_deref().unwrap_or(""))
        .bind(payload.numero.as_deref().unwrap_or(""))
        .bind(payload.bairro.as_deref().unwrap_or(""))
        .bind(payload.complemento.as_deref().unwrap_or(""))
        .execute(&mut *tx)
        .await?;
        res.last_insert_id() as i32
    };

    // Reinício diário automático da numeração sequencial (#1 a cada novo dia)
    let today_orders_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM deliv_pedidos WHERE cliente_id = ? AND DATE(data_pedido) = CURDATE()",
    )
    .bind(store_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap_or(0);

    let seq_row: Option<i32> = sqlx::query_scalar(
        "SELECT seq_atual FROM deliv_sequencial_pedidos WHERE seq_cliente_id = ? FOR UPDATE",
    )
    .bind(store_id)
    .fetch_optional(&mut *tx)
    .await?;

    let pedido_sequencial = if today_orders_count == 0 {
        if seq_row.is_some() {
            sqlx::query(
                "UPDATE deliv_sequencial_pedidos SET seq_atual = 2 WHERE seq_cliente_id = ?",
            )
            .bind(store_id)
            .execute(&mut *tx)
            .await?;
        } else {
            sqlx::query(
                "INSERT INTO deliv_sequencial_pedidos (seq_cliente_id, seq_atual) VALUES (?, 2)",
            )
            .bind(store_id)
            .execute(&mut *tx)
            .await?;
        }
        1
    } else if let Some(seq) = seq_row {
        sqlx::query(
            "UPDATE deliv_sequencial_pedidos SET seq_atual = ? WHERE seq_cliente_id = ?",
        )
        .bind(seq + 1)
        .bind(store_id)
        .execute(&mut *tx)
        .await?;
        seq
    } else {
        sqlx::query(
            "INSERT INTO deliv_sequencial_pedidos (seq_cliente_id, seq_atual) VALUES (?, 2)",
        )
        .bind(store_id)
        .execute(&mut *tx)
        .await?;
        1
    };

    let attendant_clean = payload
        .attendant_name
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();

    // Valida que o atendente informado existe e está ativo em deliv_vendedor
    if !attendant_clean.is_empty() {
        let valid_seller: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM deliv_vendedor WHERE vend_cliente_id = ? AND vend_ativo = 1 AND LOWER(TRIM(vend_nome)) = LOWER(?)",
        )
        .bind(store_id)
        .bind(&attendant_clean)
        .fetch_one(&mut *tx)
        .await
        .unwrap_or(0);

        if valid_seller == 0 {
            return Err(AppError::BadRequest(format!(
                "Atendente '{}' não está cadastrado ou ativo na equipe. Selecione um atendente válido.",
                attendant_clean
            )));
        }
    } else if payload.origem.as_deref() == Some("balcao") {
        return Err(AppError::BadRequest(
            "Selecione um atendente cadastrado para registrar o pedido no Balcão.".into(),
        ));
    }

    let lat_clean = payload
        .customer_lat
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let lng_clean = payload
        .customer_lng
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let ref_clean = payload
        .ponto_referencia
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if let Some(ref ref_v) = ref_clean {
        let _ = sqlx::query("UPDATE deliv_user SET ponto_referencia = ? WHERE id = ?")
            .bind(ref_v)
            .bind(user_id)
            .execute(&mut *tx)
            .await;
    }

    if let (Some(ref lat_v), Some(ref lng_v)) = (&lat_clean, &lng_clean) {
        let _ = sqlx::query("UPDATE deliv_user SET lat = ?, lng = ? WHERE id = ?")
            .bind(lat_v)
            .bind(lng_v)
            .bind(user_id)
            .execute(&mut *tx)
            .await;
    }

    let maps_url = match (&lat_clean, &lng_clean) {
        (Some(la), Some(ln)) => format!("https://www.google.com/maps?q={},{}", la, ln),
        _ => String::new(),
    };

    let comp_raw = payload.complemento.as_deref().unwrap_or("").trim().to_string();
    let comp_combined = match (comp_raw.is_empty(), &ref_clean) {
        (false, Some(rv)) => format!("{comp_raw} • Ref: {rv}"),
        (true, Some(rv)) => format!("Ref: {rv}"),
        _ => comp_raw.clone(),
    };

    let loyalty_eligible_cents = (subtotal_cents - desconto_cents).max(0);
    let dados_entrega_json = if effective_tipo_entrega == "entrega" {
        json!({
            "endereco": payload.endereco.unwrap_or_default(),
            "numero": payload.numero.unwrap_or_default(),
            "bairro": payload.bairro.unwrap_or_default(),
            "complemento": comp_combined,
            "ponto_referencia": ref_clean.unwrap_or_default(),
            "atendente": attendant_clean,
            "origem": payload.origem.as_deref().unwrap_or("delivery"),
            "lat": lat_clean.unwrap_or_default(),
            "lng": lng_clean.unwrap_or_default(),
            "maps_url": maps_url,
            "location_shared": !maps_url.is_empty(),
            "agendado": is_agendado,
            "agendamento_data": agend_data_clean,
            "agendamento_hora": agend_hora_clean,
            "agendamento_label": agendamento_label,
            "loyalty_logged_in": is_loyalty_logged_in,
            "loyalty_eligible_cents": loyalty_eligible_cents,
        })
        .to_string()
    } else if is_mesa {
        json!({
            "origem": "mesa",
            "mesa": mesa_clean,
            "atendente": attendant_clean,
            "pagamento_registrado": payload.payment_registered.unwrap_or(false),
            "complemento": payload.complemento.unwrap_or_default(),
            "loyalty_logged_in": is_loyalty_logged_in,
            "loyalty_eligible_cents": loyalty_eligible_cents,
        })
        .to_string()
    } else {
        let final_retirada_nome = if !retirada_nome_clean.is_empty() {
            retirada_nome_clean.clone()
        } else {
            effective_name.clone()
        };
        let final_retirada_tel = if !retirada_tel_raw.is_empty() {
            retirada_tel_raw.clone()
        } else {
            payload.customer_phone.trim().to_string()
        };
        json!({
            "origem": payload.origem.as_deref().unwrap_or("balcao"),
            "atendente": attendant_clean,
            "pagamento_registrado": payload.payment_registered.unwrap_or(false),
            "complemento": payload.complemento.unwrap_or_default(),
            "retirada_nome": final_retirada_nome,
            "retirada_telefone": final_retirada_tel,
            "agendado": is_agendado,
            "agendamento_data": agend_data_clean,
            "agendamento_hora": agend_hora_clean,
            "agendamento_label": agendamento_label,
            "loyalty_logged_in": is_loyalty_logged_in,
            "loyalty_eligible_cents": loyalty_eligible_cents,
        })
        .to_string()
    };

    let is_online_gateway_order = matches!(
        payload.meio_pagamento.trim().to_lowercase().as_str(),
        "pix_online" | "cartao_online"
    );

    let status_inicial = if is_online_gateway_order {
        7
    } else {
        match payload.status_inicial {
            Some(6) => 6,
            Some(2) => 2,
            _ => 1,
        }
    };

    let nome_retirada = if is_mesa {
        let mesa_label = format!("Mesa {}", mesa_clean);
        if effective_name.eq_ignore_ascii_case(&mesa_label) {
            Some(mesa_label)
        } else {
            Some(format!("{} • {}", mesa_label, effective_name))
        }
    } else if is_balcao {
        let final_retirada_nome = if !retirada_nome_clean.is_empty() {
            retirada_nome_clean.clone()
        } else {
            effective_name.clone()
        };
        let final_retirada_tel = if !retirada_tel_raw.is_empty() {
            retirada_tel_raw.clone()
        } else {
            payload.customer_phone.trim().to_string()
        };
        if !attendant_clean.is_empty() {
            Some(format!("{} • Atend: {}", final_retirada_nome, attendant_clean))
        } else if !final_retirada_tel.is_empty() {
            Some(format!("{} ({})", final_retirada_nome, final_retirada_tel))
        } else {
            Some(final_retirada_nome)
        }
    } else {
        None
    };

    // Brinde promocional automático: se o cliente atingiu o valor mínimo de algum brinde ativo,
    // anexa automaticamente o maior brinde desbloqueado (R$ 0,00) no pedido!
    let active_gifts = crate::routes::engagement::list_active_gifts(&state.db, store_id).await;
    if let Some(best_gift) = active_gifts
        .into_iter()
        .filter(|g| subtotal_cents >= g.valor_minimo_cents)
        .max_by_key(|g| g.valor_minimo_cents)
    {
        legacy_items.push(json!({
            "prd_id": 0,
            "prd_cod": "BRINDE",
            "prd_descr": format!("🎁 BRINDE: {}", best_gift.nome),
            "prd_qtd": 1,
            "prd_valor": 0,
            "prd_obs": if best_gift.descricao.is_empty() {
                "Brinde promocional liberado neste pedido!".to_string()
            } else {
                best_gift.descricao
            },
            "adicionais": [],
        }));
    }

    let pedido_json = serde_json::to_string(&legacy_items)
        .map_err(|e| AppError::Internal(format!("Erro ao serializar itens: {e}")))?;

    let insert_res = sqlx::query(
        r#"
        INSERT INTO deliv_pedidos
            (pedido_sequencial, cliente_id, user_id, total, desconto, frete, cupom,
             meio_pagamento, tipo_entrega, dados_entrega, troco, pedido, status,
             nome_retirada, impresso)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)
        "#,
    )
    .bind(pedido_sequencial)
    .bind(store_id)
    .bind(user_id)
    .bind(total_cents)
    .bind(desconto_cents)
    .bind(frete_cents)
    .bind(&applied_cupom)
    .bind(&payload.meio_pagamento)
    .bind(&effective_tipo_entrega)
    .bind(&dados_entrega_json)
    .bind(payload.troco.as_deref().unwrap_or(""))
    .bind(&pedido_json)
    .bind(status_inicial)
    .bind(nome_retirada)
    .execute(&mut *tx)
    .await?;

    let pedido_num = insert_res.last_insert_id() as i32;
    let rastreio = md5_hex(&pedido_num.to_string());

    sqlx::query("UPDATE deliv_pedidos SET rastreio = ? WHERE pedido_num = ?")
        .bind(&rastreio)
        .bind(pedido_num)
        .execute(&mut *tx)
        .await?;

    sqlx::query("INSERT INTO deliv_pedidos_eventos (pedido_num, status) VALUES (?, ?)")
        .bind(pedido_num)
        .bind(status_inicial)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    // Dispara aviso automático de "Pedido Recebido" no WhatsApp do cliente (em segundo plano)
    // Para pagamentos online via gateway (pix_online / cartao_online), só dispara após confirmação do pagamento!
    if !is_online_gateway_order {
        let db_wa = state.db.clone();
        tokio::spawn(async move {
            crate::routes::chatbot::notify_order_status_whatsapp(db_wa, store_id, pedido_num, 1)
                .await;
        });
    }

    // Se o pedido for pagamento online (status 7), só deduz resgate agora;
    // o ganho de carimbo/pontos só entra quando o pagamento for realmente confirmado (mark_payment_approved).
    let loyalty_points_earned = if is_loyalty_logged_in && !phone.is_empty() && phone != "00000000000" {
        if is_online_gateway_order {
            if loyalty_points_redeemed > 0 {
                let _ = crate::routes::reports_settings::apply_loyalty_for_order(
                    &state.db,
                    store_id,
                    user_id,
                    pedido_num,
                    0,
                    loyalty_points_redeemed,
                    false,
                )
                .await;
            }
            0
        } else {
            let (earned, _) = crate::routes::reports_settings::apply_loyalty_for_order(
                &state.db,
                store_id,
                user_id,
                pedido_num,
                loyalty_eligible_cents,
                loyalty_points_redeemed,
                true,
            )
            .await;
            earned
        }
    } else {
        0
    };

    Ok(Json(PlaceOrderResponse {
        pedido_num,
        pedido_sequencial,
        rastreio,
        total_cents,
        frete_cents,
        merged: false,
        rodada: 1,
        loyalty_points_earned,
        loyalty_points_redeemed,
        loyalty_discount_cents,
    }))
}

#[derive(FromRow)]
struct PublicMesaOrderRow {
    pedido_num: i32,
    pedido_sequencial: i32,
    total: i32,
    desconto: i32,
    pedido: Option<String>,
    dados_entrega: Option<String>,
    nome_retirada: Option<String>,
    tipo_entrega: String,
    data_pedido: NaiveDateTime,
}

async fn get_public_table_comanda(
    State(state): State<AppState>,
    Path((sigla, mesa)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let store_id: i32 = sqlx::query_scalar(
        "SELECT id FROM deliv_cliente WHERE sigla = ? AND ativo = 1 LIMIT 1",
    )
    .bind(sigla.trim())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Loja não encontrada".into()))?;

    let target_num = crate::routes::cadastros::extract_table_num_str(&mesa);
    let rows = sqlx::query_as::<_, PublicMesaOrderRow>(
        r#"
        SELECT pedido_num, pedido_sequencial,
               CAST(COALESCE(total, 0) AS SIGNED) AS total,
               CAST(COALESCE(desconto, 0) AS SIGNED) AS desconto,
               pedido, dados_entrega, nome_retirada, tipo_entrega, data_pedido
        FROM deliv_pedidos
        WHERE cliente_id = ? AND status NOT IN (4, 5, 6)
          AND (tipo_entrega = 'mesa' OR dados_entrega LIKE '%"mesa"%')
        ORDER BY pedido_num ASC
        "#,
    )
    .bind(store_id)
    .fetch_all(&state.db)
    .await?;

    let matched: Vec<PublicMesaOrderRow> = rows
        .into_iter()
        .filter(|r| {
            crate::routes::cadastros::order_matches_table(
                r.dados_entrega.as_deref(),
                r.nome_retirada.as_deref(),
                &r.tipo_entrega,
                &target_num,
            )
        })
        .collect();

    if matched.is_empty() {
        return Ok(Json(json!({
            "open": false,
            "mesa": target_num,
            "total_cents": 0,
            "desconto_cents": 0,
            "rodadas": 0,
            "items": []
        })));
    }

    let mut all_items: Vec<Value> = Vec::new();
    let mut total_cents = 0i32;
    let mut desconto_cents = 0i32;
    let mut max_rodada = 1i32;
    for r in &matched {
        total_cents += r.total;
        desconto_cents += r.desconto;
        if let Some(raw) = r.pedido.as_deref() {
            if let Ok(arr) = serde_json::from_str::<Vec<Value>>(raw) {
                for it in arr {
                    if let Some(rd) = it.get("rodada").and_then(|v| v.as_i64()) {
                        max_rodada = max_rodada.max(rd as i32);
                    }
                    all_items.push(it);
                }
            }
        }
    }

    let first = &matched[0];
    Ok(Json(json!({
        "open": true,
        "mesa": target_num,
        "pedido_num": first.pedido_num,
        "pedido_sequencial": first.pedido_sequencial,
        "total_cents": total_cents,
        "desconto_cents": desconto_cents,
        "rodadas": max_rodada,
        "opened_at": first.data_pedido.format("%H:%M").to_string(),
        "items": all_items
    })))
}

#[derive(FromRow)]
struct TrackOrderRow {
    pedido_num: i32,
    pedido_sequencial: i32,
    cliente_id: i32,
    total: i32,
    frete: i32,
    desconto: i32,
    meio_pagamento: String,
    tipo_entrega: String,
    dados_entrega: Option<String>,
    pedido: Option<String>,
    status: i32,
    data_pedido: NaiveDateTime,
    rastreio: String,
    cliente_nome: Option<String>,
    cliente_logo: Option<String>,
    whatsapp: Option<String>,
    user_nome: Option<String>,
    status_descr: Option<String>,
    driver_name: Option<String>,
    driver_vehicle: Option<String>,
    driver_plate: Option<String>,
}

#[derive(FromRow, Serialize)]
struct TrackEventDto {
    status: i32,
    status_descr: String,
    data_evento: NaiveDateTime,
}

#[derive(Serialize)]
struct TrackOrderResponse {
    pedido_num: i32,
    pedido_sequencial: i32,
    rastreio: String,
    status: i32,
    status_descr: String,
    store_name: String,
    store_logo: String,
    store_whatsapp: String,
    customer_name: String,
    tipo_entrega: String,
    meio_pagamento: String,
    total_cents: i32,
    frete_cents: i32,
    desconto_cents: i32,
    dados_entrega: Value,
    items: Value,
    data_pedido: String,
    driver_name: String,
    driver_vehicle: String,
    driver_plate: String,
    events: Vec<TrackEventDto>,
    theme: crate::routes::cadastros::StorefrontTheme,
    pix_key: String,
    pix_beneficiario: String,
    picpay_link: String,
    gateway_provider: String,
    online_payment: Option<crate::routes::payment_gateway::OnlinePaymentDto>,
}

async fn track_order(
    State(state): State<AppState>,
    Path(rastreio): Path<String>,
) -> ApiResult<Json<TrackOrderResponse>> {
    let row = sqlx::query_as::<_, TrackOrderRow>(
        r#"
        SELECT d.pedido_num, d.pedido_sequencial, d.cliente_id,
               CAST(d.total AS SIGNED) AS total,
               CAST(d.frete AS SIGNED) AS frete,
               CAST(d.desconto AS SIGNED) AS desconto,
               d.meio_pagamento, d.tipo_entrega, d.dados_entrega, d.pedido,
               d.status, d.data_pedido, d.rastreio,
               dc.nome AS cliente_nome, dc.logo AS cliente_logo, dc.whatsapp,
               du.nome AS user_nome,
               ds.status_descr,
               de.nome AS driver_name,
               de.veiculo AS driver_vehicle,
               de.placa AS driver_plate
        FROM deliv_pedidos AS d
        LEFT JOIN deliv_cliente AS dc ON dc.id = d.cliente_id
        LEFT JOIN deliv_user AS du ON du.id = d.user_id
        LEFT JOIN deliv_status AS ds ON ds.id = d.status
        LEFT JOIN deliv_entregadores AS de ON de.id = d.entregador_id
        WHERE d.rastreio = ?
        LIMIT 1
        "#,
    )
    .bind(rastreio.trim())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Pedido não encontrado".into()))?;

    let events = sqlx::query_as::<_, TrackEventDto>(
        r#"
        SELECT e.status, s.status_descr, e.data_evento
        FROM deliv_pedidos_eventos AS e
        JOIN deliv_status AS s ON s.id = e.status
        WHERE e.pedido_num = ?
        ORDER BY e.data_evento ASC
        "#,
    )
    .bind(row.pedido_num)
    .fetch_all(&state.db)
    .await?;

    let theme = crate::routes::cadastros::load_storefront_theme(&state.db, row.cliente_id).await;

    let pix_row: Option<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT chave_pix, nome_beneficiario FROM deliv_config_pagamentos WHERE cliente_id = ? LIMIT 1",
    )
    .bind(row.cliente_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let picpay_link: String = sqlx::query_scalar(
        "SELECT picpay FROM deliv_dados_entrega WHERE de_cliente_id = ? AND COALESCE(enable_picpay, 0) = 1 LIMIT 1",
    )
    .bind(row.cliente_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .flatten()
    .unwrap_or_default();

    let (pix_key, pix_beneficiario) = match pix_row {
        Some((k, b)) => (k.unwrap_or_default(), b.unwrap_or_default()),
        None => (String::new(), String::new()),
    };

    let gw_summary =
        crate::routes::payment_gateway::load_public_gateway_summary(&state.db, row.cliente_id)
            .await;
    let online_payment =
        crate::routes::payment_gateway::load_online_payment_by_rastreio(&state.db, &row.rastreio)
            .await;

    let items: Value = row
        .pedido
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_else(|| Value::Array(vec![]));
    let dados_entrega: Value = row
        .dados_entrega
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or(Value::Null);

    Ok(Json(TrackOrderResponse {
        pedido_num: row.pedido_num,
        pedido_sequencial: row.pedido_sequencial,
        rastreio: row.rastreio,
        status: row.status,
        status_descr: row.status_descr.unwrap_or_else(|| "Em andamento".into()),
        store_name: row.cliente_nome.unwrap_or_else(|| "Fortal Delivery".into()),
        store_logo: row.cliente_logo.unwrap_or_default(),
        store_whatsapp: row.whatsapp.unwrap_or_default(),
        customer_name: row.user_nome.unwrap_or_default(),
        tipo_entrega: row.tipo_entrega,
        meio_pagamento: row.meio_pagamento,
        total_cents: row.total,
        frete_cents: row.frete,
        desconto_cents: row.desconto,
        dados_entrega,
        items,
        data_pedido: row.data_pedido.format("%Y-%m-%d %H:%M:%S").to_string(),
        driver_name: row.driver_name.unwrap_or_default(),
        driver_vehicle: row.driver_vehicle.unwrap_or_default(),
        driver_plate: row.driver_plate.unwrap_or_default(),
        events,
        theme,
        pix_key,
        pix_beneficiario,
        picpay_link,
        gateway_provider: gw_summary.active_provider,
        online_payment,
    }))
}

// ==================== CUSTOMER PHONE LOGIN ====================

#[derive(Deserialize)]
struct CustomerLookupQuery {
    phone: String,
    token: Option<String>,
}

#[derive(Deserialize)]
struct CustomerLoginPayload {
    phone: String,
    nome: Option<String>,
    password: Option<String>,
    update_profile: Option<bool>,
    endereco: Option<String>,
    numero: Option<String>,
    bairro: Option<String>,
    complemento: Option<String>,
    ponto_referencia: Option<String>,
    lat: Option<String>,
    lng: Option<String>,
}

#[derive(FromRow)]
struct CustomerUserRow {
    id: i32,
    nome: String,
    celular: String,
    endereco: Option<String>,
    numero: Option<String>,
    bairro: Option<String>,
    complemento: Option<String>,
    ponto_referencia: Option<String>,
    lat: Option<String>,
    lng: Option<String>,
    senha_hash: Option<String>,
}

#[derive(FromRow)]
struct CustomerRecentOrderRow {
    pedido_num: i32,
    pedido_sequencial: i32,
    rastreio: String,
    status: i32,
    status_descr: Option<String>,
    total: i32,
    tipo_entrega: String,
    data_pedido: NaiveDateTime,
}

#[derive(Serialize)]
struct CustomerProfileDto {
    id: i32,
    nome: String,
    celular: String,
    endereco: String,
    numero: String,
    bairro: String,
    complemento: String,
    ponto_referencia: String,
    lat: String,
    lng: String,
}

#[derive(Serialize)]
struct CustomerRecentOrderDto {
    pedido_num: i32,
    pedido_sequencial: i32,
    rastreio: String,
    status: i32,
    status_descr: String,
    total_cents: i32,
    tipo_entrega: String,
    data_pedido: String,
}

#[derive(FromRow)]
struct CustomerAddressRow {
    id: i32,
    apelido: String,
    endereco: String,
    numero: String,
    bairro: String,
    complemento: String,
    ponto_referencia: String,
    lat: Option<String>,
    lng: Option<String>,
    is_principal: i8,
}

#[derive(Serialize)]
struct CustomerAddressDto {
    id: i32,
    apelido: String,
    endereco: String,
    numero: String,
    bairro: String,
    complemento: String,
    ponto_referencia: String,
    lat: String,
    lng: String,
    is_principal: bool,
}

#[derive(FromRow)]
struct CustomerLoyaltyHistoryRow {
    id: i32,
    tipo: String,
    pontos: i32,
    descricao: String,
    created_at: NaiveDateTime,
}

#[derive(Serialize)]
struct CustomerLoyaltyHistoryDto {
    id: i32,
    tipo: String,
    pontos: i32,
    descricao: String,
    created_at: String,
}

#[derive(Serialize)]
struct CustomerSessionResponse {
    found: bool,
    requires_password: bool,
    needs_password_setup: bool,
    session_token: Option<String>,
    customer_first_name: Option<String>,
    customer: Option<CustomerProfileDto>,
    addresses: Vec<CustomerAddressDto>,
    orders_count: i64,
    recent_orders: Vec<CustomerRecentOrderDto>,
    loyalty_points: i32,
    loyalty_history: Vec<CustomerLoyaltyHistoryDto>,
}

fn hash_customer_password(store_id: i32, raw: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(format!("fortal_cust_v1:{store_id}:{}", raw.trim()));
    hex::encode(hasher.finalize())
}

fn customer_session_token(store_id: i32, user_id: i32, senha_hash: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(format!("fortal_cust_sess_v1:{store_id}:{user_id}:{senha_hash}"));
    hex::encode(hasher.finalize())
}

fn generate_reset_code_6(store_id: i32, user_id: i32) -> String {
    use sha2::{Digest, Sha256};
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut hasher = Sha256::new();
    hasher.update(format!("fortal_reset:{store_id}:{user_id}:{nanos}"));
    let digest = hasher.finalize();
    let num = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 900_000 + 100_000;
    format!("{num:06}")
}

async fn ensure_customer_password_col(db: &sqlx::MySqlPool) {
    let _ = sqlx::query(
        "ALTER TABLE deliv_user ADD COLUMN IF NOT EXISTS senha_hash VARCHAR(128) NULL",
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        "ALTER TABLE deliv_user ADD COLUMN IF NOT EXISTS ponto_referencia VARCHAR(255) NULL",
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        "ALTER TABLE deliv_user ADD COLUMN IF NOT EXISTS reset_code VARCHAR(12) NULL",
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        "ALTER TABLE deliv_user ADD COLUMN IF NOT EXISTS reset_code_expires DATETIME NULL",
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_user_enderecos (
            id INT AUTO_INCREMENT PRIMARY KEY,
            cliente_id INT NOT NULL,
            user_id INT NOT NULL,
            apelido VARCHAR(60) NOT NULL DEFAULT 'Casa',
            endereco VARCHAR(255) NOT NULL DEFAULT '',
            numero VARCHAR(40) NOT NULL DEFAULT '',
            bairro VARCHAR(120) NOT NULL DEFAULT '',
            complemento VARCHAR(160) NOT NULL DEFAULT '',
            ponto_referencia VARCHAR(255) NOT NULL DEFAULT '',
            lat VARCHAR(32) NULL,
            lng VARCHAR(32) NULL,
            is_principal TINYINT(1) NOT NULL DEFAULT 0,
            created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
            INDEX idx_user_end (cliente_id, user_id)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;
}

fn normalize_br_phone(raw: &str) -> String {
    let mut digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() > 11 && digits.starts_with("55") {
        digits = digits[2..].to_string();
    }
    if digits.len() == 12 && digits.starts_with('0') {
        digits = digits[1..].to_string();
    }
    if digits.len() == 11 && digits.starts_with('0') {
        digits = digits[1..].to_string();
    }
    digits
}

fn br_phone_variants(phone_digits: &str) -> (String, String, String, String) {
    let v1 = phone_digits.to_string();
    let v2 = format!("55{v1}");
    let alt = if v1.len() == 11 && v1.as_bytes().get(2) == Some(&b'9') {
        format!("{}{}", &v1[..2], &v1[3..])
    } else if v1.len() == 10 {
        format!("{}9{}", &v1[..2], &v1[2..])
    } else {
        v1.clone()
    };
    let v4 = format!("55{alt}");
    (v1, v2, alt, v4)
}

async fn load_customer_session(
    db: &sqlx::MySqlPool,
    store_id: i32,
    user: CustomerUserRow,
) -> ApiResult<CustomerSessionResponse> {
    let orders_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM deliv_pedidos WHERE cliente_id = ? AND user_id = ? AND status != 5",
    )
    .bind(store_id)
    .bind(user.id)
    .fetch_one(db)
    .await
    .unwrap_or(0);

    let recent_rows = sqlx::query_as::<_, CustomerRecentOrderRow>(
        r#"
        SELECT d.pedido_num,
               COALESCE(d.pedido_sequencial, d.pedido_num) AS pedido_sequencial,
               d.rastreio,
               d.status,
               ds.status_descr,
               CAST(d.total AS SIGNED) AS total,
               d.tipo_entrega,
               d.data_pedido
        FROM deliv_pedidos AS d
        LEFT JOIN deliv_status AS ds ON ds.id = d.status
        WHERE d.cliente_id = ? AND d.user_id = ?
        ORDER BY d.data_pedido DESC
        LIMIT 8
        "#,
    )
    .bind(store_id)
    .bind(user.id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    let recent_orders = recent_rows
        .into_iter()
        .map(|r| CustomerRecentOrderDto {
            pedido_num: r.pedido_num,
            pedido_sequencial: r.pedido_sequencial,
            rastreio: r.rastreio,
            status: r.status,
            status_descr: r.status_descr.unwrap_or_else(|| "Em andamento".into()),
            total_cents: r.total,
            tipo_entrega: r.tipo_entrega,
            data_pedido: r.data_pedido.format("%d/%m/%Y %H:%M").to_string(),
        })
        .collect();

    let loyalty_points =
        crate::routes::reports_settings::get_customer_loyalty_points(db, store_id, user.id).await;

    let loyalty_hist_rows = sqlx::query_as::<_, CustomerLoyaltyHistoryRow>(
        r#"
        SELECT id,
               COALESCE(tipo, 'ganho') AS tipo,
               CAST(pontos AS SIGNED) AS pontos,
               COALESCE(descricao, '') AS descricao,
               created_at
        FROM deliv_fidelidade_extrato
        WHERE cliente_id = ? AND user_id = ?
        ORDER BY id DESC
        LIMIT 6
        "#,
    )
    .bind(store_id)
    .bind(user.id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    let loyalty_history: Vec<CustomerLoyaltyHistoryDto> = loyalty_hist_rows
        .into_iter()
        .map(|h| CustomerLoyaltyHistoryDto {
            id: h.id,
            tipo: h.tipo,
            pontos: h.pontos,
            descricao: h.descricao,
            created_at: h.created_at.format("%d/%m %H:%M").to_string(),
        })
        .collect();

    let mut addr_rows = sqlx::query_as::<_, CustomerAddressRow>(
        r#"
        SELECT id,
               COALESCE(apelido, 'Casa') AS apelido,
               COALESCE(endereco, '') AS endereco,
               COALESCE(numero, '') AS numero,
               COALESCE(bairro, '') AS bairro,
               COALESCE(complemento, '') AS complemento,
               COALESCE(ponto_referencia, '') AS ponto_referencia,
               lat, lng,
               COALESCE(is_principal, 0) AS is_principal
        FROM deliv_user_enderecos
        WHERE cliente_id = ? AND user_id = ?
        ORDER BY is_principal DESC, id DESC
        "#,
    )
    .bind(store_id)
    .bind(user.id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    // Migra automaticamente o endereço legado único do deliv_user para a lista de múltiplos endereços
    if addr_rows.is_empty() {
        let legacy_end = user.endereco.as_deref().unwrap_or("").trim();
        if !legacy_end.is_empty() {
            let legacy_num = user.numero.as_deref().unwrap_or("").trim();
            let legacy_bairro = user.bairro.as_deref().unwrap_or("").trim();
            let legacy_comp = user.complemento.as_deref().unwrap_or("").trim();
            let legacy_ref = user.ponto_referencia.as_deref().unwrap_or("").trim();
            if let Ok(ins) = sqlx::query(
                r#"
                INSERT INTO deliv_user_enderecos
                    (cliente_id, user_id, apelido, endereco, numero, bairro, complemento, ponto_referencia, lat, lng, is_principal)
                VALUES (?, ?, 'Casa', ?, ?, ?, ?, ?, ?, ?, 1)
                "#,
            )
            .bind(store_id)
            .bind(user.id)
            .bind(legacy_end)
            .bind(legacy_num)
            .bind(legacy_bairro)
            .bind(legacy_comp)
            .bind(legacy_ref)
            .bind(&user.lat)
            .bind(&user.lng)
            .execute(db)
            .await
            {
                addr_rows.push(CustomerAddressRow {
                    id: ins.last_insert_id() as i32,
                    apelido: "Casa".to_string(),
                    endereco: legacy_end.to_string(),
                    numero: legacy_num.to_string(),
                    bairro: legacy_bairro.to_string(),
                    complemento: legacy_comp.to_string(),
                    ponto_referencia: legacy_ref.to_string(),
                    lat: user.lat.clone(),
                    lng: user.lng.clone(),
                    is_principal: 1,
                });
            }
        }
    }

    let addresses: Vec<CustomerAddressDto> = addr_rows
        .into_iter()
        .map(|a| CustomerAddressDto {
            id: a.id,
            apelido: a.apelido,
            endereco: a.endereco,
            numero: a.numero,
            bairro: a.bairro,
            complemento: a.complemento,
            ponto_referencia: a.ponto_referencia,
            lat: a.lat.unwrap_or_default(),
            lng: a.lng.unwrap_or_default(),
            is_principal: a.is_principal == 1,
        })
        .collect();

    let session_token = user
        .senha_hash
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|h| customer_session_token(store_id, user.id, h));

    Ok(CustomerSessionResponse {
        found: true,
        requires_password: false,
        needs_password_setup: false,
        session_token,
        customer_first_name: user.nome.split_whitespace().next().map(|s| s.to_string()),
        customer: Some(CustomerProfileDto {
            id: user.id,
            nome: user.nome,
            celular: user.celular,
            endereco: user.endereco.unwrap_or_default(),
            numero: user.numero.unwrap_or_default(),
            bairro: user.bairro.unwrap_or_default(),
            complemento: user.complemento.unwrap_or_default(),
            ponto_referencia: user.ponto_referencia.unwrap_or_default(),
            lat: user.lat.unwrap_or_default(),
            lng: user.lng.unwrap_or_default(),
        }),
        addresses,
        orders_count,
        recent_orders,
        loyalty_points,
        loyalty_history,
    })
}

async fn find_customer_by_digits(
    db: &sqlx::MySqlPool,
    store_id: i32,
    phone_digits: &str,
) -> ApiResult<Option<CustomerUserRow>> {
    ensure_customer_password_col(db).await;
    let (v1, v2, v3, v4) = br_phone_variants(phone_digits);
    let user = sqlx::query_as::<_, CustomerUserRow>(
        r#"
        SELECT id, nome, celular, endereco, numero, bairro, complemento,
               COALESCE(ponto_referencia, '') AS ponto_referencia,
               CAST(lat AS CHAR) AS lat, CAST(lng AS CHAR) AS lng,
               senha_hash
        FROM deliv_user
        WHERE cliente_id = ?
          AND COALESCE(isMesa, 0) = 0
          AND REPLACE(REPLACE(REPLACE(REPLACE(REPLACE(celular, '(', ''), ')', ''), '-', ''), ' ', ''), '+', '') IN (?, ?, ?, ?)
        ORDER BY (senha_hash IS NOT NULL AND senha_hash != '') DESC, data_ultima_compra DESC, id DESC
        LIMIT 1
        "#,
    )
    .bind(store_id)
    .bind(&v1)
    .bind(&v2)
    .bind(&v3)
    .bind(&v4)
    .fetch_optional(db)
    .await?;
    Ok(user)
}

async fn lookup_customer_by_phone(
    State(state): State<AppState>,
    Path(sigla): Path<String>,
    Query(q): Query<CustomerLookupQuery>,
) -> ApiResult<Json<CustomerSessionResponse>> {
    let digits = normalize_br_phone(&q.phone);
    if digits.len() < 10 || digits.len() > 11 {
        return Err(AppError::BadRequest(
            "Informe um telefone válido com DDD (10 ou 11 dígitos)".into(),
        ));
    }

    let store_id: i32 = sqlx::query_scalar(
        "SELECT id FROM deliv_cliente WHERE sigla = ? AND ativo = 1 LIMIT 1",
    )
    .bind(sigla.trim())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Loja não encontrada".into()))?;

    // Senha agora é obrigatória globalmente no cardápio online para proteger contas dos clientes
    let store_requires_pwd = true;

    if let Some(user) = find_customer_by_digits(&state.db, store_id, &digits).await? {
        let existing_hash = user
            .senha_hash
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        // Se o navegador já enviou um session_token válido, restaura a sessão automaticamente
        if let (Some(h), Some(tok)) = (existing_hash, q.token.as_deref().map(str::trim).filter(|s| !s.is_empty())) {
            if tok == customer_session_token(store_id, user.id, h) {
                let session = load_customer_session(&state.db, store_id, user).await?;
                return Ok(Json(session));
            }
        }

        let has_pwd = existing_hash.is_some();
        if store_requires_pwd || has_pwd {
            return Ok(Json(CustomerSessionResponse {
                found: true,
                requires_password: true,
                needs_password_setup: !has_pwd,
                session_token: None,
                customer_first_name: user.nome.split_whitespace().next().map(|s| s.to_string()),
                customer: None,
                addresses: vec![],
                orders_count: 0,
                recent_orders: vec![],
                loyalty_points: 0,
                loyalty_history: vec![],
            }));
        }
        let session = load_customer_session(&state.db, store_id, user).await?;
        return Ok(Json(session));
    }

    Ok(Json(CustomerSessionResponse {
        found: false,
        requires_password: true,
        needs_password_setup: true,
        session_token: None,
        customer_first_name: None,
        customer: None,
        addresses: vec![],
        orders_count: 0,
        recent_orders: vec![],
        loyalty_points: 0,
        loyalty_history: vec![],
    }))
}

async fn register_or_login_customer(
    State(state): State<AppState>,
    Path(sigla): Path<String>,
    Json(p): Json<CustomerLoginPayload>,
) -> ApiResult<Json<CustomerSessionResponse>> {
    let digits = normalize_br_phone(&p.phone);
    if digits.len() < 10 || digits.len() > 11 {
        return Err(AppError::BadRequest(
            "Informe um telefone válido com DDD (10 ou 11 dígitos)".into(),
        ));
    }

    let store_id: i32 = sqlx::query_scalar(
        "SELECT id FROM deliv_cliente WHERE sigla = ? AND ativo = 1 LIMIT 1",
    )
    .bind(sigla.trim())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Loja não encontrada".into()))?;

    let store_requires_pwd = true;
    let raw_pwd = p.password.as_deref().unwrap_or("").trim();
    let is_profile_update = p.update_profile.unwrap_or(false);

    if let Some(mut user) = find_customer_by_digits(&state.db, store_id, &digits).await? {
        let existing_hash = user
            .senha_hash
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        if let Some(stored_hash) = existing_hash {
            if !is_profile_update {
                if raw_pwd.is_empty() {
                    return Err(AppError::BadRequest(
                        "Digite sua senha para acessar sua conta.".into(),
                    ));
                }
                if hash_customer_password(store_id, raw_pwd) != stored_hash {
                    return Err(AppError::BadRequest(
                        "Senha incorreta. Verifique e tente novamente.".into(),
                    ));
                }
            } else if !raw_pwd.is_empty() {
                if raw_pwd.len() < 4 {
                    return Err(AppError::BadRequest(
                        "A senha deve ter pelo menos 4 caracteres.".into(),
                    ));
                }
                let new_hash = hash_customer_password(store_id, raw_pwd);
                sqlx::query("UPDATE deliv_user SET senha_hash = ? WHERE id = ?")
                    .bind(&new_hash)
                    .bind(user.id)
                    .execute(&state.db)
                    .await?;
                user.senha_hash = Some(new_hash);
            }
        } else if store_requires_pwd || !raw_pwd.is_empty() {
            if raw_pwd.len() < 4 {
                return Err(AppError::BadRequest(
                    "Crie uma senha de pelo menos 4 caracteres para proteger sua conta.".into(),
                ));
            }
            let new_hash = hash_customer_password(store_id, raw_pwd);
            sqlx::query("UPDATE deliv_user SET senha_hash = ? WHERE id = ?")
                .bind(&new_hash)
                .bind(user.id)
                .execute(&state.db)
                .await?;
            user.senha_hash = Some(new_hash);
        }

        let nome = p
            .nome
            .as_deref()
            .map(str::trim)
            .filter(|s| s.len() >= 2)
            .unwrap_or(&user.nome)
            .to_string();
        let next_end = p
            .endereco
            .as_deref()
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| user.endereco.clone().unwrap_or_default());
        let next_num = p
            .numero
            .as_deref()
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| user.numero.clone().unwrap_or_default());
        let next_bairro = p
            .bairro
            .as_deref()
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| user.bairro.clone().unwrap_or_default());
        let next_comp = p
            .complemento
            .as_deref()
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| user.complemento.clone().unwrap_or_default());
        let next_ref = p
            .ponto_referencia
            .as_deref()
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| user.ponto_referencia.clone().unwrap_or_default());
        let next_lat = p
            .lat
            .as_deref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| user.lat.clone());
        let next_lng = p
            .lng
            .as_deref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| user.lng.clone());

        sqlx::query(
            "UPDATE deliv_user SET nome = ?, endereco = ?, numero = ?, bairro = ?, complemento = ?, ponto_referencia = ?, lat = ?, lng = ? WHERE id = ?",
        )
        .bind(&nome)
        .bind(&next_end)
        .bind(&next_num)
        .bind(&next_bairro)
        .bind(&next_comp)
        .bind(&next_ref)
        .bind(&next_lat)
        .bind(&next_lng)
        .bind(user.id)
        .execute(&state.db)
        .await?;

        user.nome = nome;
        user.endereco = Some(next_end);
        user.numero = Some(next_num);
        user.bairro = Some(next_bairro);
        user.complemento = Some(next_comp);
        user.ponto_referencia = Some(next_ref);
        user.lat = next_lat;
        user.lng = next_lng;
        let session = load_customer_session(&state.db, store_id, user).await?;
        return Ok(Json(session));
    }

    let nome = p.nome.as_deref().unwrap_or("").trim();
    if nome.len() < 2 {
        return Err(AppError::BadRequest("Informe seu nome para continuar".into()));
    }

    let senha_hash: Option<String> = if store_requires_pwd || !raw_pwd.is_empty() {
        if raw_pwd.len() < 4 {
            return Err(AppError::BadRequest(
                "Crie uma senha de pelo menos 4 caracteres para proteger sua conta.".into(),
            ));
        }
        Some(hash_customer_password(store_id, raw_pwd))
    } else {
        None
    };

    let init_end = p.endereco.as_deref().unwrap_or("").trim().to_string();
    let init_num = p.numero.as_deref().unwrap_or("").trim().to_string();
    let init_bairro = p.bairro.as_deref().unwrap_or("").trim().to_string();
    let init_comp = p.complemento.as_deref().unwrap_or("").trim().to_string();
    let init_ref = p.ponto_referencia.as_deref().unwrap_or("").trim().to_string();
    let init_lat = p.lat.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let init_lng = p.lng.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);

    let res = sqlx::query(
        "INSERT INTO deliv_user (cliente_id, nome, celular, endereco, numero, bairro, complemento, ponto_referencia, lat, lng, senha_hash, data_ultima_compra) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NOW())",
    )
    .bind(store_id)
    .bind(nome)
    .bind(&digits)
    .bind(&init_end)
    .bind(&init_num)
    .bind(&init_bairro)
    .bind(&init_comp)
    .bind(&init_ref)
    .bind(&init_lat)
    .bind(&init_lng)
    .bind(&senha_hash)
    .execute(&state.db)
    .await?;

    let new_id = res.last_insert_id() as i32;
    let _ = crate::routes::reports_settings::grant_welcome_loyalty_bonus(&state.db, store_id, new_id).await;
    let user = CustomerUserRow {
        id: new_id,
        nome: nome.to_string(),
        celular: digits,
        endereco: Some(init_end),
        numero: Some(init_num),
        bairro: Some(init_bairro),
        complemento: Some(init_comp),
        ponto_referencia: Some(init_ref),
        lat: init_lat,
        lng: init_lng,
        senha_hash,
    };
    let session = load_customer_session(&state.db, store_id, user).await?;
    Ok(Json(session))
}

#[derive(Deserialize)]
struct SaveCustomerAddressPayload {
    phone: String,
    id: Option<i32>,
    apelido: Option<String>,
    nome: Option<String>,
    endereco: String,
    numero: String,
    bairro: Option<String>,
    complemento: Option<String>,
    ponto_referencia: String,
    lat: Option<String>,
    lng: Option<String>,
    set_principal: Option<bool>,
}

#[derive(Deserialize)]
struct SelectCustomerAddressPayload {
    phone: String,
}

async fn save_customer_address(
    State(state): State<AppState>,
    Path(sigla): Path<String>,
    Json(p): Json<SaveCustomerAddressPayload>,
) -> ApiResult<Json<CustomerSessionResponse>> {
    let digits = normalize_br_phone(&p.phone);
    if digits.len() < 10 || digits.len() > 11 {
        return Err(AppError::BadRequest("Telefone inválido".into()));
    }
    let endereco = p.endereco.trim();
    let numero = p.numero.trim();
    let ponto_ref = p.ponto_referencia.trim();
    if endereco.is_empty() || numero.is_empty() {
        return Err(AppError::BadRequest("Informe a Rua/Avenida e o Número.".into()));
    }
    if ponto_ref.is_empty() {
        return Err(AppError::BadRequest("Informe o Ponto de Referência (obrigatório).".into()));
    }

    let store_id: i32 = sqlx::query_scalar(
        "SELECT id FROM deliv_cliente WHERE sigla = ? AND ativo = 1 LIMIT 1",
    )
    .bind(sigla.trim())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Loja não encontrada".into()))?;

    let mut user = find_customer_by_digits(&state.db, store_id, &digits)
        .await?
        .ok_or_else(|| AppError::NotFound("Cliente não encontrado".into()))?;

    let apelido = p
        .apelido
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Outro endereço");
    let bairro = p.bairro.as_deref().unwrap_or("").trim();
    let complemento = p.complemento.as_deref().unwrap_or("").trim();
    let lat = p.lat.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let lng = p.lng.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let make_principal = p.set_principal.unwrap_or(true);

    if let Some(new_nome) = p.nome.as_deref().map(str::trim).filter(|s| s.len() >= 2) {
        let _ = sqlx::query("UPDATE deliv_user SET nome = ? WHERE id = ?")
            .bind(new_nome)
            .bind(user.id)
            .execute(&state.db)
            .await;
        user.nome = new_nome.to_string();
    }

    if make_principal {
        let _ = sqlx::query(
            "UPDATE deliv_user_enderecos SET is_principal = 0 WHERE cliente_id = ? AND user_id = ?",
        )
        .bind(store_id)
        .bind(user.id)
        .execute(&state.db)
        .await;
    }

    if let Some(addr_id) = p.id {
        sqlx::query(
            r#"
            UPDATE deliv_user_enderecos
            SET apelido = ?, endereco = ?, numero = ?, bairro = ?, complemento = ?, ponto_referencia = ?, lat = ?, lng = ?,
                is_principal = CASE WHEN ? THEN 1 ELSE is_principal END
            WHERE id = ? AND cliente_id = ? AND user_id = ?
            "#,
        )
        .bind(apelido)
        .bind(endereco)
        .bind(numero)
        .bind(bairro)
        .bind(complemento)
        .bind(ponto_ref)
        .bind(&lat)
        .bind(&lng)
        .bind(make_principal)
        .bind(addr_id)
        .bind(store_id)
        .bind(user.id)
        .execute(&state.db)
        .await?;
    } else {
        sqlx::query(
            r#"
            INSERT INTO deliv_user_enderecos
                (cliente_id, user_id, apelido, endereco, numero, bairro, complemento, ponto_referencia, lat, lng, is_principal)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(store_id)
        .bind(user.id)
        .bind(apelido)
        .bind(endereco)
        .bind(numero)
        .bind(bairro)
        .bind(complemento)
        .bind(ponto_ref)
        .bind(&lat)
        .bind(&lng)
        .bind(if make_principal { 1 } else { 0 })
        .execute(&state.db)
        .await?;
    }

    if make_principal {
        sqlx::query(
            "UPDATE deliv_user SET endereco = ?, numero = ?, bairro = ?, complemento = ?, ponto_referencia = ?, lat = ?, lng = ? WHERE id = ?",
        )
        .bind(endereco)
        .bind(numero)
        .bind(bairro)
        .bind(complemento)
        .bind(ponto_ref)
        .bind(&lat)
        .bind(&lng)
        .bind(user.id)
        .execute(&state.db)
        .await?;

        user.endereco = Some(endereco.to_string());
        user.numero = Some(numero.to_string());
        user.bairro = Some(bairro.to_string());
        user.complemento = Some(complemento.to_string());
        user.ponto_referencia = Some(ponto_ref.to_string());
        user.lat = lat;
        user.lng = lng;
    }

    let session = load_customer_session(&state.db, store_id, user).await?;
    Ok(Json(session))
}

async fn select_customer_address(
    State(state): State<AppState>,
    Path((sigla, addr_id)): Path<(String, i32)>,
    Json(p): Json<SelectCustomerAddressPayload>,
) -> ApiResult<Json<CustomerSessionResponse>> {
    let digits = normalize_br_phone(&p.phone);
    let store_id: i32 = sqlx::query_scalar(
        "SELECT id FROM deliv_cliente WHERE sigla = ? AND ativo = 1 LIMIT 1",
    )
    .bind(sigla.trim())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Loja não encontrada".into()))?;

    let mut user = find_customer_by_digits(&state.db, store_id, &digits)
        .await?
        .ok_or_else(|| AppError::NotFound("Cliente não encontrado".into()))?;

    let addr = sqlx::query_as::<_, CustomerAddressRow>(
        r#"
        SELECT id, COALESCE(apelido, 'Casa') AS apelido, COALESCE(endereco, '') AS endereco,
               COALESCE(numero, '') AS numero, COALESCE(bairro, '') AS bairro,
               COALESCE(complemento, '') AS complemento, COALESCE(ponto_referencia, '') AS ponto_referencia,
               lat, lng, COALESCE(is_principal, 0) AS is_principal
        FROM deliv_user_enderecos
        WHERE id = ? AND cliente_id = ? AND user_id = ?
        LIMIT 1
        "#,
    )
    .bind(addr_id)
    .bind(store_id)
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Endereço não encontrado".into()))?;

    let _ = sqlx::query(
        "UPDATE deliv_user_enderecos SET is_principal = 0 WHERE cliente_id = ? AND user_id = ?",
    )
    .bind(store_id)
    .bind(user.id)
    .execute(&state.db)
    .await;

    let _ = sqlx::query(
        "UPDATE deliv_user_enderecos SET is_principal = 1 WHERE id = ? AND cliente_id = ? AND user_id = ?",
    )
    .bind(addr_id)
    .bind(store_id)
    .bind(user.id)
    .execute(&state.db)
    .await;

    let _ = sqlx::query(
        "UPDATE deliv_user SET endereco = ?, numero = ?, bairro = ?, complemento = ?, ponto_referencia = ?, lat = ?, lng = ? WHERE id = ?",
    )
    .bind(&addr.endereco)
    .bind(&addr.numero)
    .bind(&addr.bairro)
    .bind(&addr.complemento)
    .bind(&addr.ponto_referencia)
    .bind(&addr.lat)
    .bind(&addr.lng)
    .bind(user.id)
    .execute(&state.db)
    .await;

    user.endereco = Some(addr.endereco);
    user.numero = Some(addr.numero);
    user.bairro = Some(addr.bairro);
    user.complemento = Some(addr.complemento);
    user.ponto_referencia = Some(addr.ponto_referencia);
    user.lat = addr.lat;
    user.lng = addr.lng;

    let session = load_customer_session(&state.db, store_id, user).await?;
    Ok(Json(session))
}

async fn delete_customer_address(
    State(state): State<AppState>,
    Path((sigla, addr_id)): Path<(String, i32)>,
    Query(q): Query<CustomerLookupQuery>,
) -> ApiResult<Json<CustomerSessionResponse>> {
    let digits = normalize_br_phone(&q.phone);
    let store_id: i32 = sqlx::query_scalar(
        "SELECT id FROM deliv_cliente WHERE sigla = ? AND ativo = 1 LIMIT 1",
    )
    .bind(sigla.trim())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Loja não encontrada".into()))?;

    let mut user = find_customer_by_digits(&state.db, store_id, &digits)
        .await?
        .ok_or_else(|| AppError::NotFound("Cliente não encontrado".into()))?;

    let _ = sqlx::query(
        "DELETE FROM deliv_user_enderecos WHERE id = ? AND cliente_id = ? AND user_id = ?",
    )
    .bind(addr_id)
    .bind(store_id)
    .bind(user.id)
    .execute(&state.db)
    .await?;

    // Garante que algum endereço restante vire principal
    let next_addr = sqlx::query_as::<_, CustomerAddressRow>(
        r#"
        SELECT id, COALESCE(apelido, 'Casa') AS apelido, COALESCE(endereco, '') AS endereco,
               COALESCE(numero, '') AS numero, COALESCE(bairro, '') AS bairro,
               COALESCE(complemento, '') AS complemento, COALESCE(ponto_referencia, '') AS ponto_referencia,
               lat, lng, COALESCE(is_principal, 0) AS is_principal
        FROM deliv_user_enderecos
        WHERE cliente_id = ? AND user_id = ?
        ORDER BY is_principal DESC, id DESC
        LIMIT 1
        "#,
    )
    .bind(store_id)
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?;

    if let Some(na) = next_addr {
        let _ = sqlx::query("UPDATE deliv_user_enderecos SET is_principal = 1 WHERE id = ?")
            .bind(na.id)
            .execute(&state.db)
            .await;
        let _ = sqlx::query(
            "UPDATE deliv_user SET endereco = ?, numero = ?, bairro = ?, complemento = ?, ponto_referencia = ?, lat = ?, lng = ? WHERE id = ?",
        )
        .bind(&na.endereco)
        .bind(&na.numero)
        .bind(&na.bairro)
        .bind(&na.complemento)
        .bind(&na.ponto_referencia)
        .bind(&na.lat)
        .bind(&na.lng)
        .bind(user.id)
        .execute(&state.db)
        .await;
        user.endereco = Some(na.endereco);
        user.numero = Some(na.numero);
        user.bairro = Some(na.bairro);
        user.complemento = Some(na.complemento);
        user.ponto_referencia = Some(na.ponto_referencia);
        user.lat = na.lat;
        user.lng = na.lng;
    } else {
        let _ = sqlx::query(
            "UPDATE deliv_user SET endereco = '', numero = '', bairro = '', complemento = '', ponto_referencia = '', lat = NULL, lng = NULL WHERE id = ?",
        )
        .bind(user.id)
        .execute(&state.db)
        .await;
        user.endereco = Some(String::new());
        user.numero = Some(String::new());
        user.bairro = Some(String::new());
        user.complemento = Some(String::new());
        user.ponto_referencia = Some(String::new());
        user.lat = None;
        user.lng = None;
    }

    let session = load_customer_session(&state.db, store_id, user).await?;
    Ok(Json(session))
}

#[derive(Deserialize)]
struct ForgotPasswordPayload {
    phone: String,
}

#[derive(Deserialize)]
struct ResetPasswordPayload {
    phone: String,
    code: String,
    new_password: String,
}

async fn forgot_customer_password(
    State(state): State<AppState>,
    Path(sigla): Path<String>,
    Json(p): Json<ForgotPasswordPayload>,
) -> ApiResult<Json<Value>> {
    let digits = normalize_br_phone(&p.phone);
    if digits.len() < 10 || digits.len() > 11 {
        return Err(AppError::BadRequest(
            "Informe um telefone válido com DDD.".into(),
        ));
    }

    let store_row: Option<(i32, String)> = sqlx::query_as(
        "SELECT id, nome FROM deliv_cliente WHERE sigla = ? AND ativo = 1 LIMIT 1",
    )
    .bind(sigla.trim())
    .fetch_optional(&state.db)
    .await?;
    let (store_id, store_name) =
        store_row.ok_or_else(|| AppError::NotFound("Loja não encontrada".into()))?;

    let user = find_customer_by_digits(&state.db, store_id, &digits)
        .await?
        .ok_or_else(|| AppError::NotFound("Nenhuma conta encontrada com este telefone.".into()))?;

    let code = generate_reset_code_6(store_id, user.id);
    sqlx::query(
        "UPDATE deliv_user SET reset_code = ?, reset_code_expires = DATE_ADD(NOW(), INTERVAL 15 MINUTE) WHERE id = ?",
    )
    .bind(&code)
    .bind(user.id)
    .execute(&state.db)
    .await?;

    let msg = format!(
        "🔐 *{store_name}* — Recuperação de senha\n\nSeu código de verificação é: *{code}*\n\nDigite este código no cardápio para cadastrar uma nova senha. Ele vale por 15 minutos."
    );

    match crate::routes::chatbot::send_store_whatsapp_text(&state.db, store_id, &user.celular, &msg).await {
        Ok(()) => Ok(Json(json!({
            "sent": true,
            "via_whatsapp": true,
            "message": "Enviamos um código de 6 dígitos para o seu WhatsApp!"
        }))),
        Err(err) => {
            tracing::warn!("Falha ao enviar código de recuperação via WhatsApp (loja {}): {}", store_id, err);
            Err(AppError::BadRequest(
                "Não foi possível enviar o código no WhatsApp automaticamente agora. Verifique se o WhatsApp da loja está conectado ou tente novamente em instantes.".into(),
            ))
        }
    }
}

#[derive(Deserialize)]
struct VerifyResetCodePayload {
    phone: String,
    code: String,
}

async fn verify_customer_reset_code(
    State(state): State<AppState>,
    Path(sigla): Path<String>,
    Json(p): Json<VerifyResetCodePayload>,
) -> ApiResult<Json<Value>> {
    let digits = normalize_br_phone(&p.phone);
    if digits.len() < 10 || digits.len() > 11 {
        return Err(AppError::BadRequest("Telefone inválido.".into()));
    }
    let code_clean = p.code.trim();
    if code_clean.len() != 6 || !code_clean.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::BadRequest(
            "Digite o código de 6 dígitos recebido no WhatsApp.".into(),
        ));
    }

    let store_id: i32 = sqlx::query_scalar(
        "SELECT id FROM deliv_cliente WHERE sigla = ? AND ativo = 1 LIMIT 1",
    )
    .bind(sigla.trim())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Loja não encontrada".into()))?;

    let user = find_customer_by_digits(&state.db, store_id, &digits)
        .await?
        .ok_or_else(|| AppError::NotFound("Cliente não encontrado.".into()))?;

    let valid: Option<i32> = sqlx::query_scalar(
        "SELECT id FROM deliv_user WHERE id = ? AND reset_code = ? AND reset_code_expires >= NOW() LIMIT 1",
    )
    .bind(user.id)
    .bind(code_clean)
    .fetch_optional(&state.db)
    .await?;

    if valid.is_none() {
        return Err(AppError::BadRequest(
            "Código inválido ou expirado. Confira no WhatsApp ou peça um novo código.".into(),
        ));
    }

    Ok(Json(json!({ "valid": true })))
}

async fn reset_customer_password(
    State(state): State<AppState>,
    Path(sigla): Path<String>,
    Json(p): Json<ResetPasswordPayload>,
) -> ApiResult<Json<CustomerSessionResponse>> {
    let digits = normalize_br_phone(&p.phone);
    if digits.len() < 10 || digits.len() > 11 {
        return Err(AppError::BadRequest("Telefone inválido.".into()));
    }
    let code_clean = p.code.trim();
    if code_clean.len() != 6 || !code_clean.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::BadRequest("Digite o código de 6 dígitos recebido no WhatsApp.".into()));
    }
    let new_pwd = p.new_password.trim();
    if new_pwd.len() < 4 {
        return Err(AppError::BadRequest("A nova senha deve ter pelo menos 4 caracteres.".into()));
    }

    let store_id: i32 = sqlx::query_scalar(
        "SELECT id FROM deliv_cliente WHERE sigla = ? AND ativo = 1 LIMIT 1",
    )
    .bind(sigla.trim())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Loja não encontrada".into()))?;

    let mut user = find_customer_by_digits(&state.db, store_id, &digits)
        .await?
        .ok_or_else(|| AppError::NotFound("Cliente não encontrado.".into()))?;

    let valid: Option<i32> = sqlx::query_scalar(
        "SELECT id FROM deliv_user WHERE id = ? AND reset_code = ? AND reset_code_expires >= NOW() LIMIT 1",
    )
    .bind(user.id)
    .bind(code_clean)
    .fetch_optional(&state.db)
    .await?;

    if valid.is_none() {
        return Err(AppError::BadRequest(
            "Código inválido ou expirado. Peça um novo código no WhatsApp.".into(),
        ));
    }

    let new_hash = hash_customer_password(store_id, new_pwd);
    sqlx::query(
        "UPDATE deliv_user SET senha_hash = ?, reset_code = NULL, reset_code_expires = NULL WHERE id = ?",
    )
    .bind(&new_hash)
    .bind(user.id)
    .execute(&state.db)
    .await?;

    user.senha_hash = Some(new_hash);
    let session = load_customer_session(&state.db, store_id, user).await?;
    Ok(Json(session))
}
