-- Additive migration for full Fortal Delivery v2 parity (MariaDB)
ALTER TABLE `deliv_user`
  ADD COLUMN IF NOT EXISTS `isMesa` tinyint(1) NOT NULL DEFAULT 0;

ALTER TABLE `deliv_pedidos`
  ADD COLUMN IF NOT EXISTS `valor_corrida` int(11) NOT NULL DEFAULT 0,
  ADD COLUMN IF NOT EXISTS `pago_entregador` tinyint(1) NOT NULL DEFAULT 0;

CREATE TABLE IF NOT EXISTS `deliv_vendedor` (
  `vend_id` int(11) NOT NULL AUTO_INCREMENT,
  `vend_cliente_id` int(11) NOT NULL,
  `vend_nome` varchar(255) NOT NULL,
  `vend_whatsApp` varchar(50) DEFAULT '',
  `vend_ativo` tinyint(1) NOT NULL DEFAULT 1,
  PRIMARY KEY (`vend_id`),
  KEY `idx_vend_cliente` (`vend_cliente_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS `deliv_config_pagamentos` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `cliente_id` int(11) NOT NULL,
  `aceita_pix` tinyint(1) NOT NULL DEFAULT 1,
  `aceita_cartao` tinyint(1) NOT NULL DEFAULT 1,
  `aceita_dinheiro` tinyint(1) NOT NULL DEFAULT 1,
  `chave_pix` varchar(255) DEFAULT '',
  PRIMARY KEY (`id`),
  UNIQUE KEY `uniq_pag_cliente` (`cliente_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

INSERT IGNORE INTO `deliv_config_pagamentos` (`cliente_id`, `aceita_pix`, `aceita_cartao`, `aceita_dinheiro`, `chave_pix`)
VALUES (1, 1, 1, 1, 'pix@fortaldelivery.com.br');

INSERT IGNORE INTO `deliv_cupom` (`cupom_id`, `cupom_cliente_id`, `cupom_codigo`, `cupom_desconto`, `cupom_data_ate`)
VALUES (1, 1, 'BEMVINDO10', 1000, '2027-12-31');

INSERT IGNORE INTO `deliv_vendedor` (`vend_id`, `vend_cliente_id`, `vend_nome`, `vend_whatsApp`, `vend_ativo`)
VALUES (1, 1, 'Atendimento Balcão', '85999999999', 1);
