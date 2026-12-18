# FortalDelivery — Backend (API Rust)

API REST de alta performance do **FortalDelivery v2**, construída em **Rust** (Axum 0.8 + SQLx 0.8 + Tokio + Reqwest) conectada ao banco MySQL/MariaDB.

## Módulos da API
- `auth` & `access`: login JWT, perfis de acesso e permissões por usuário.
- `public`: vitrine do cardápio, criação e rastreamento de pedidos, múltiplos endereços do cliente, senha obrigatória com recuperação por código de 6 dígitos no WhatsApp, cupons e fidelidade.
- `orders` & `dashboard`: gestão de pedidos, KDS, métricas e faturamento.
- `menu` & `cadastros`: categorias, produtos, adicionais, combos, mesas/comandas, bairros, entregadores e áreas de entrega.
- `payment_gateway`: integração nativa Mercado Pago & PagSeguro (PIX e Cartão) + webhook de confirmação automática.
- `chatbot`: integração WhatsApp via Evolution API (QR Code no painel, bot de 4 opções, notificações automáticas de status e envio de código de recuperação).
- `engagement`: brindes promocionais automáticos e avaliações pós-entrega.
- `ifood`: polling e integração de pedidos iFood.

## Como rodar localmente

1. Copie `.env.example` para `.env` e preencha `DATABASE_URL` e `JWT_SECRET`:
   ```bash
   cp .env.example .env
   ```
2. Compile e execute:
   ```bash
   cargo run
   ```
3. Verifique a saúde da API em:
   ```
   GET http://127.0.0.1:3001/api/health
   ```
