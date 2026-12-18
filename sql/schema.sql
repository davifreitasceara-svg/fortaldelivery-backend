-- Fortal Delivery v2 - Schema compatível 100% com as tabelas legadas MySQL/MariaDB
-- Pode ser aplicado em um banco vazio local; em produção, as tabelas existentes são compatíveis.

SET FOREIGN_KEY_CHECKS = 0;

DROP TABLE IF EXISTS `deliv_pedidos_eventos`;
DROP TABLE IF EXISTS `deliv_pedidos`;
DROP TABLE IF EXISTS `deliv_adc_prd`;
DROP TABLE IF EXISTS `deliv_adicionais`;
DROP TABLE IF EXISTS `deliv_produtos`;
DROP TABLE IF EXISTS `deliv_sub_categorias`;
DROP TABLE IF EXISTS `deliv_categorias`;
DROP TABLE IF EXISTS `deliv_entregadores`;
DROP TABLE IF EXISTS `deliv_dados_entrega`;
DROP TABLE IF EXISTS `deliv_funcionamento`;
DROP TABLE IF EXISTS `deliv_sequencial_pedidos`;
DROP TABLE IF EXISTS `deliv_user`;
DROP TABLE IF EXISTS `deliv_user_cliente`;
DROP TABLE IF EXISTS `deliv_cliente`;
DROP TABLE IF EXISTS `deliv_status`;
DROP TABLE IF EXISTS `deliv_config`;
DROP TABLE IF EXISTS `deliv_impressoras`;
DROP TABLE IF EXISTS `deliv_multi_lojas`;
DROP TABLE IF EXISTS `deliv_bairros`;
DROP TABLE IF EXISTS `deliv_entrega_bairro`;
DROP TABLE IF EXISTS `deliv_cupom`;

SET FOREIGN_KEY_CHECKS = 1;

CREATE TABLE `deliv_cliente` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `nome` varchar(255) NOT NULL,
  `sigla` varchar(100) NOT NULL,
  `email` varchar(255) DEFAULT '',
  `doc` varchar(50) DEFAULT '',
  `contato_1` varchar(50) DEFAULT '',
  `whatsapp` varchar(50) DEFAULT '',
  `cep` varchar(20) DEFAULT '',
  `endereco` varchar(255) DEFAULT '',
  `numero` varchar(50) DEFAULT '',
  `bairro` varchar(100) DEFAULT '',
  `cidade` varchar(100) DEFAULT 'Fortaleza',
  `estado` varchar(10) DEFAULT 'CE',
  `ativo` int(11) NOT NULL DEFAULT 1,
  `funcao` varchar(100) DEFAULT '',
  `desc_landpage` text DEFAULT NULL,
  `logo` varchar(255) DEFAULT '',
  `bkg` varchar(255) DEFAULT '',
  `id_land` int(11) NOT NULL DEFAULT 0,
  `isLand` int(11) NOT NULL DEFAULT 0,
  `isDark` int(11) NOT NULL DEFAULT 0,
  `status_alerta` int(11) NOT NULL DEFAULT 1,
  `status_impressao` int(11) NOT NULL DEFAULT 0,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uniq_sigla` (`sigla`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_user_cliente` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `cliente_id` int(11) NOT NULL,
  `username` varchar(100) NOT NULL,
  `password` varchar(255) NOT NULL,
  `role` varchar(50) NOT NULL DEFAULT 'client',
  PRIMARY KEY (`id`),
  KEY `idx_user_cliente` (`cliente_id`),
  KEY `idx_username` (`username`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_config` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `config_key` varchar(100) NOT NULL,
  `config_value` text DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_status` (
  `id` int(11) NOT NULL,
  `status_descr` varchar(100) NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_sequencial_pedidos` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `seq_cliente_id` int(11) NOT NULL,
  `seq_atual` int(11) NOT NULL DEFAULT 1,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uniq_seq_cliente` (`seq_cliente_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_user` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `cliente_id` int(11) NOT NULL DEFAULT 1,
  `nome` varchar(255) NOT NULL,
  `celular` varchar(50) NOT NULL DEFAULT '',
  `email` varchar(255) DEFAULT '',
  `cpf` varchar(50) DEFAULT '',
  `bairro` varchar(100) DEFAULT '',
  `endereco` varchar(255) DEFAULT '',
  `numero` varchar(50) DEFAULT '',
  `complemento` varchar(255) DEFAULT '',
  `cep` varchar(20) DEFAULT '',
  `cidade` varchar(100) DEFAULT 'Fortaleza',
  `estado` varchar(10) DEFAULT 'CE',
  `data_ultima_compra` datetime DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_user_celular` (`cliente_id`, `celular`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_entregadores` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `cliente_id` int(11) NOT NULL,
  `nome` varchar(255) NOT NULL,
  `celular` varchar(50) DEFAULT '',
  `status` varchar(50) NOT NULL DEFAULT 'ATIVO',
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_categorias` (
  `cat_id` int(11) NOT NULL AUTO_INCREMENT,
  `cliente_id` int(11) NOT NULL,
  `cat_descr` varchar(255) NOT NULL,
  `cat_disponivel` int(11) NOT NULL DEFAULT 1,
  `cat_prioridade` int(11) NOT NULL DEFAULT 0,
  `show_img` int(11) NOT NULL DEFAULT 1,
  PRIMARY KEY (`cat_id`),
  KEY `idx_cat_cliente` (`cliente_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_sub_categorias` (
  `sub_id` int(11) NOT NULL AUTO_INCREMENT,
  `cliente_id` int(11) NOT NULL,
  `sub_descr` varchar(255) NOT NULL,
  PRIMARY KEY (`sub_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_produtos` (
  `prd_id` int(11) NOT NULL AUTO_INCREMENT,
  `cliente_id` int(11) NOT NULL,
  `prd_codigo` int(11) NOT NULL DEFAULT 0,
  `prd_descr` varchar(255) NOT NULL,
  `prd_obs` text DEFAULT NULL,
  `prd_preco` int(11) NOT NULL DEFAULT 0 COMMENT 'Preço em centavos (ex: 2590 = R$ 25,90)',
  `prd_apartir` int(11) NOT NULL DEFAULT 0,
  `prd_categoria` int(11) NOT NULL DEFAULT 0,
  `prd_sub` int(11) NOT NULL DEFAULT 0,
  `prd_adicionais` int(11) NOT NULL DEFAULT 0,
  `prd_grp` int(11) NOT NULL DEFAULT 0,
  `prd_adc_limit` int(11) NOT NULL DEFAULT 0,
  `prd_adc_mult` int(11) NOT NULL DEFAULT 0,
  `prd_img` varchar(255) DEFAULT '',
  `prd_disponivel` int(11) NOT NULL DEFAULT 1,
  `visible` int(11) NOT NULL DEFAULT 1,
  PRIMARY KEY (`prd_id`),
  KEY `idx_prd_cliente` (`cliente_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_adicionais` (
  `adc_id` int(11) NOT NULL AUTO_INCREMENT,
  `cliente_id` int(11) NOT NULL,
  `adc_cod` int(11) NOT NULL DEFAULT 0,
  `adc_descr` varchar(255) NOT NULL,
  `adc_detalhes` text DEFAULT NULL,
  `adc_valor` int(11) NOT NULL DEFAULT 0 COMMENT 'Valor em centavos',
  `adc_comentario` varchar(255) DEFAULT '',
  `adc_is_ativo` int(11) NOT NULL DEFAULT 1,
  PRIMARY KEY (`adc_id`),
  KEY `idx_adc_cliente` (`cliente_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_adc_prd` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `cliente_id` int(11) NOT NULL,
  `prd_id` int(11) NOT NULL,
  `prd_adc_id` int(11) NOT NULL,
  PRIMARY KEY (`id`),
  KEY `idx_adc_prd` (`cliente_id`, `prd_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_pedidos` (
  `pedido_num` int(11) NOT NULL AUTO_INCREMENT,
  `pedido_sequencial` int(11) NOT NULL DEFAULT 1,
  `cliente_id` int(11) NOT NULL,
  `user_id` int(11) NOT NULL,
  `entregador_id` int(11) DEFAULT NULL,
  `total` int(11) NOT NULL DEFAULT 0 COMMENT 'Total em centavos',
  `desconto` int(11) NOT NULL DEFAULT 0 COMMENT 'Desconto em centavos',
  `frete` int(11) NOT NULL DEFAULT 0 COMMENT 'Frete em centavos',
  `cupom` varchar(50) DEFAULT '',
  `meio_pagamento` varchar(50) NOT NULL DEFAULT 'pix',
  `tipo_entrega` varchar(50) NOT NULL DEFAULT 'entrega',
  `dados_entrega` text DEFAULT NULL COMMENT 'JSON do endereço de entrega',
  `troco` varchar(50) DEFAULT '',
  `pedido` longtext DEFAULT NULL COMMENT 'JSON dos itens do pedido',
  `status` int(11) NOT NULL DEFAULT 1,
  `data_pedido` datetime NOT NULL DEFAULT CURRENT_TIMESTAMP,
  `rastreio` varchar(64) DEFAULT '',
  `impresso` int(11) NOT NULL DEFAULT 0,
  `comprovante` varchar(255) DEFAULT '',
  `agendado` tinyint(1) NOT NULL DEFAULT 0,
  `data_agendamento` varchar(100) DEFAULT NULL,
  `obs_agendamento` text DEFAULT NULL,
  `nome_retirada` varchar(255) DEFAULT NULL,
  PRIMARY KEY (`pedido_num`),
  KEY `idx_ped_cliente_status` (`cliente_id`, `status`),
  KEY `idx_ped_rastreio` (`rastreio`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_pedidos_eventos` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `pedido_num` int(11) NOT NULL,
  `status` int(11) NOT NULL,
  `data_evento` datetime NOT NULL DEFAULT CURRENT_TIMESTAMP,
  PRIMARY KEY (`id`),
  KEY `idx_ev_pedido` (`pedido_num`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_dados_entrega` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `de_cliente_id` int(11) NOT NULL,
  `tempo_balcao` varchar(50) DEFAULT '20-30 min',
  `tempo_entrega` varchar(50) DEFAULT '35-50 min',
  `enable_balcao` int(11) NOT NULL DEFAULT 1,
  `enable_entrega` int(11) NOT NULL DEFAULT 1,
  `enable_agendamento` tinyint(1) NOT NULL DEFAULT 0,
  `valor_distancia` int(11) NOT NULL DEFAULT 600 COMMENT 'Taxa padrão em centavos',
  `distancia` int(11) NOT NULL DEFAULT 10,
  `picpay` varchar(255) DEFAULT '',
  `enable_picpay` int(11) NOT NULL DEFAULT 0,
  `enable_uber` int(11) NOT NULL DEFAULT 0,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uniq_de_cliente` (`de_cliente_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_funcionamento` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `func_cliente_id` int(11) NOT NULL,
  `func_dias` varchar(50) NOT NULL DEFAULT '1-1-1-1-1-1-1',
  `func_hora` varchar(255) NOT NULL DEFAULT '00:00-23:59.00:00-23:59.00:00-23:59.00:00-23:59.00:00-23:59.00:00-23:59.00:00-23:59',
  PRIMARY KEY (`id`),
  UNIQUE KEY `uniq_func_cliente` (`func_cliente_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_impressoras` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `imp_cliente_id` int(11) NOT NULL,
  `imp_descr` varchar(255) DEFAULT '',
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_multi_lojas` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `multi_cliente_id` int(11) NOT NULL,
  `filial_id` int(11) NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_bairros` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `bairro` varchar(100) NOT NULL,
  `cidade` varchar(100) NOT NULL,
  `estado` varchar(10) NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_entrega_bairro` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `cliente_id` int(11) NOT NULL,
  `bairro_id` int(11) NOT NULL,
  `valor` int(11) NOT NULL DEFAULT 600 COMMENT 'Valor em centavos',
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE `deliv_cupom` (
  `cupom_id` int(11) NOT NULL AUTO_INCREMENT,
  `cupom_cliente_id` int(11) NOT NULL,
  `cupom_codigo` varchar(50) NOT NULL,
  `cupom_desconto` int(11) NOT NULL DEFAULT 0 COMMENT 'Desconto em centavos ou %',
  `cupom_data_ate` date DEFAULT NULL,
  PRIMARY KEY (`cupom_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

-- ==========================================
-- DADOS INICIAIS DE DEMONSTRAÇÃO
-- ==========================================

INSERT INTO `deliv_status` (`id`, `status_descr`) VALUES
(1, 'Novo Pedido'),
(2, 'Em Preparo'),
(3, 'Saiu para Entrega'),
(4, 'Entregue'),
(5, 'Cancelado'),
(6, 'Finalizado'),
(7, 'Aguardando Pagamento'),
(8, 'Confirmado'),
(11, 'Despachado'),
(12, 'Pronto para Retirada');

INSERT INTO `deliv_cliente` (`id`, `nome`, `sigla`, `email`, `whatsapp`, `endereco`, `numero`, `bairro`, `cidade`, `estado`, `ativo`) VALUES
(1, 'Fortal Burger & Grill', 'fortal', 'contato@fortaldelivery.com.br', '85999999999', 'Av. Beira Mar', '1500', 'Meireles', 'Fortaleza', 'CE', 1);

INSERT INTO `deliv_user_cliente` (`id`, `cliente_id`, `username`, `password`, `role`) VALUES
(1, 1, 'admin', MD5('admin123'), 'master'),
(2, 1, 'loja', MD5('loja123'), 'client');

INSERT INTO `deliv_dados_entrega` (`de_cliente_id`, `tempo_balcao`, `tempo_entrega`, `enable_balcao`, `enable_entrega`, `valor_distancia`, `distancia`) VALUES
(1, '15-25 min', '30-45 min', 1, 1, 700, 12);

INSERT INTO `deliv_funcionamento` (`func_cliente_id`, `func_dias`, `func_hora`) VALUES
(1, '1-1-1-1-1-1-1', '00:00-23:59.00:00-23:59.00:00-23:59.00:00-23:59.00:00-23:59.00:00-23:59.00:00-23:59');

INSERT INTO `deliv_sequencial_pedidos` (`seq_cliente_id`, `seq_atual`) VALUES (1, 3);

INSERT INTO `deliv_entregadores` (`id`, `cliente_id`, `nome`, `celular`, `status`) VALUES
(1, 1, 'Carlos Motoboy', '85987654321', 'ATIVO'),
(2, 1, 'João Entregas', '85981234567', 'ATIVO');

INSERT INTO `deliv_bairros` (`id`, `bairro`, `cidade`, `estado`) VALUES
(1, 'Meireles', 'Fortaleza', 'CE'),
(2, 'Aldeota', 'Fortaleza', 'CE'),
(3, 'Centro', 'Fortaleza', 'CE'),
(4, 'Cocó', 'Fortaleza', 'CE'),
(5, 'Papicu', 'Fortaleza', 'CE');

INSERT INTO `deliv_entrega_bairro` (`cliente_id`, `bairro_id`, `valor`) VALUES
(1, 1, 500),
(1, 2, 600),
(1, 3, 800),
(1, 4, 700),
(1, 5, 700);

INSERT INTO `deliv_categorias` (`cat_id`, `cliente_id`, `cat_descr`, `cat_disponivel`, `cat_prioridade`, `show_img`) VALUES
(1, 1, 'Hambúrgueres Artesanais', 1, 10, 1),
(2, 1, 'Acompanhamentos', 1, 5, 1),
(3, 1, 'Bebidas', 1, 1, 1);

INSERT INTO `deliv_produtos` (`prd_id`, `cliente_id`, `prd_codigo`, `prd_descr`, `prd_obs`, `prd_preco`, `prd_categoria`, `prd_adicionais`, `prd_disponivel`, `visible`) VALUES
(1, 1, 101, 'Fortal Clássico', 'Blend 180g na brasa, queijo cheddar inglês, cebola caramelizada e maionese da casa no pão brioche.', 3290, 1, 1, 1, 1),
(2, 1, 102, 'Duplo Bacon Smash', 'Dois smash burgers 90g, dobro de cheddar, bacon crocante artesanal e molho barbecue defumado.', 3890, 1, 1, 1, 1),
(3, 1, 103, 'Veggie Grill', 'Hambúrguer de grão-de-bico com especiarias, queijo coalho grelhado, rúcula e tomate seco.', 2990, 1, 1, 1, 1),
(4, 1, 201, 'Batata Frita Rústica', 'Porção generosa de batatas com páprica defumada, alecrim e maionese de alho.', 1890, 2, 0, 1, 1),
(5, 1, 202, 'Anéis de Cebola (10 un)', 'Cebolas empanadas crocantes acompanhadas de molho barbecue.', 2190, 2, 0, 1, 1),
(6, 1, 301, 'Coca-Cola Lata 350ml', 'Bem gelada.', 650, 3, 0, 1, 1),
(7, 1, 302, 'Suco Natural de Cajá 400ml', 'Polpa fresca da fruta.', 950, 3, 0, 1, 1);

INSERT INTO `deliv_adicionais` (`adc_id`, `cliente_id`, `adc_cod`, `adc_descr`, `adc_valor`, `adc_is_ativo`) VALUES
(1, 1, 1, 'Bacon Crocante Extra', 600, 1),
(2, 1, 2, 'Queijo Cheddar Extra', 450, 1),
(3, 1, 3, 'Hambúrguer Extra 180g', 1200, 1),
(4, 1, 4, 'Maionese de Alho Extra', 300, 1);

INSERT INTO `deliv_adc_prd` (`cliente_id`, `prd_id`, `prd_adc_id`) VALUES
(1, 1, 1), (1, 1, 2), (1, 1, 3), (1, 1, 4),
(1, 2, 1), (1, 2, 2), (1, 2, 3), (1, 2, 4),
(1, 3, 2), (1, 3, 4);

INSERT INTO `deliv_user` (`id`, `cliente_id`, `nome`, `celular`, `bairro`, `endereco`, `numero`, `complemento`, `cidade`, `estado`) VALUES
(1, 1, 'Maria Oliveira', '85991112222', 'Meireles', 'Rua Silva Jatahy', '420', 'Apto 802', 'Fortaleza', 'CE'),
(2, 1, 'Pedro Santos', '85993334444', 'Aldeota', 'Rua Padre Valdevino', '1100', 'Casa B', 'Fortaleza', 'CE');

INSERT INTO `deliv_pedidos` (`pedido_num`, `pedido_sequencial`, `cliente_id`, `user_id`, `entregador_id`, `total`, `desconto`, `frete`, `meio_pagamento`, `tipo_entrega`, `dados_entrega`, `pedido`, `status`, `rastreio`) VALUES
(1, 1, 1, 1, NULL, 5180, 0, 500, 'pix', 'entrega',
 '{"endereco":"Rua Silva Jatahy","numero":"420","bairro":"Meireles","complemento":"Apto 802"}',
 '[{"prd_id":1,"prd_cod":101,"prd_descr":"Fortal Clássico","prd_qtd":1,"prd_valor":3290,"prd_obs":"Ponto da carne ao ponto","adicionais":[{"adc_id":1,"adc_descr":"Bacon Crocante Extra","adc_qtd":1,"adc_valor":600}]},{"prd_id":4,"prd_cod":201,"prd_descr":"Batata Frita Rústica","prd_qtd":1,"prd_valor":1890,"prd_obs":"","adicionais":[]}]',
 1, MD5('1')),
(2, 2, 1, 2, 1, 4540, 0, 600, 'cartao', 'entrega',
 '{"endereco":"Rua Padre Valdevino","numero":"1100","bairro":"Aldeota","complemento":"Casa B"}',
 '[{"prd_id":2,"prd_cod":102,"prd_descr":"Duplo Bacon Smash","prd_qtd":1,"prd_valor":3890,"prd_obs":"","adicionais":[]},{"prd_id":6,"prd_cod":301,"prd_descr":"Coca-Cola Lata 350ml","prd_qtd":1,"prd_valor":650,"prd_obs":"","adicionais":[]}]',
 2, MD5('2'));

INSERT INTO `deliv_pedidos_eventos` (`pedido_num`, `status`) VALUES
(1, 1),
(2, 1),
(2, 2);
