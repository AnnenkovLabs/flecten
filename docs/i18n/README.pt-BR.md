<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/hero-en-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../assets/readme/hero-en-light.svg">
  <img src="../assets/readme/hero-en-dark.svg" alt="Flecten: O harness desktop para programar no ritmo em que você pensa. Banner vetorial com o ícone Prism F e suporte aos temas escuro e claro." width="840">
</picture>

<p>
  <a href="../../CHANGELOG.md"><img src="https://img.shields.io/badge/vers%C3%A3o-0.2.4%20Beta-b7a1e8?style=flat-square" alt="Versão: 0.2.4 Beta"></a>
  <a href="../../LICENSE"><img src="https://img.shields.io/badge/licen%C3%A7a-AGPL--3.0-7c65b8?style=flat-square" alt="Licença: AGPL-3.0"></a>
  <img src="https://img.shields.io/badge/plataformas-Win%20%C2%B7%20Linux%20%C2%B7%20macOS-242428?style=flat-square" alt="Plataformas: Windows, Linux, macOS">
  <a href="../../README.md"><img src="https://img.shields.io/badge/lang-English-a6c19f?style=flat-square" alt="Read in English"></a>
</p>

<p>
  <a href="../../README.md">English</a> · <a href="README.ru.md">Русский</a> · <a href="README.uk.md">Українська</a> · <a href="README.es.md">Español</a> · <strong>Português (Brasil)</strong> · <a href="README.ja.md">日本語</a> · <a href="README.zh-Hans.md">简体中文</a>
</p>

<p><strong>Enquanto o Talker conversa com você, o Worker trabalha por você.</strong><br>
Fale com seu agente de código em velocidade humana enquanto ele edita, testa e entrega em segundo plano: UI interativa dentro das respostas, um clone 3D com opinião forte que defende seu bom gosto e busca no código que acerta a função exata no primeiro turno.</p>

<br>

<img src="../assets/desktop.png" alt="Captura da tela principal do Flecten: seletor superior Agent/IDE, barra lateral esquerda com Twin, Dictionary, Modules e projeto atlas, tarefa de auditoria do checkout, barra de aprovação do Twin ('Twin accepted the result: Clean, direct, no fluff.', Corrections 0/4), cartão HTML interativo dentro da resposta com 4 métricas (2 Blockers, 2 files Scope, -62% Steps, 12/12 Tests), tabela ordenável com links para Cart.tsx e api.ts:11 e botões clicáveis de ação bidirecional (Apply both, GuestFlow only, Open in IDE) acima do campo de chat." width="880">

<br><br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/glance-en-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../assets/readme/glance-en-light.svg">
  <img src="../assets/readme/glance-en-dark.svg" alt="Infográfico do Flecten num relance: 5 métricas principais (resposta do Talker abaixo de 1 s, busca AST + BM25 em 25-40 ms, 3.52x menos tokens novos, 10 ferramentas importadas no Twin, 0 memórias inventadas) e 4 pilares (Diálogo e UI, Velocidade e busca, Bom gosto e memória, Fluxo e segurança)." width="840">
</picture>

</div>

<details>
<summary>Resumo em texto do banner principal, captura do workspace e métricas (versão acessível)</summary>

- **Banner principal:** `Flecten` - *O harness desktop para programar no ritmo em que você pensa.*
- **Captura do workspace (`docs/assets/desktop.png`):** Interface desktop nativa em tema escuro com alternador `Agent | IDE` no topo, navegação à esquerda (`New task`, `Search tasks`, `Twin`, `Dictionary`, `Modules`, projeto `atlas`) e abas da tarefa (`Conversation`, `Changes`, `History`, `Terminal`, `Worker activity 2`, `Side by side`). Abaixo do cabeçalho, o personagem 3D peludo Twin confirma `Twin accepted the result: Clean, direct, no fluff.` (`Corrections: 0 / 4`). Dentro da resposta, um cartão HTML interativo mostra 4 blocos de métricas (`2 Blockers`, `2 files Scope`, `-62% Steps`, `12 / 12 Tests`), uma tabela ordenável (`Cart.tsx` / `Signup gate` / `High` e `api.ts:11` / `Retry key` / `High`) e botões clicáveis (`Apply both`, `GuestFlow only`, `Open in IDE`) com o rótulo `Next step (clicks go straight to the model)`.
- **Métricas num relance (`docs/assets/readme/glance-en-dark.svg`):**
  - `< 1 s` resposta do Talker | `25-40 ms` busca AST + BM25 | `3.52x` menos tokens novos | `10 ferramentas` importadas no Twin | `0` memórias inventadas
  - **Diálogo e UI:** Respostas HTML interativas, Talker instantâneo, Branches no chat, IDE integrado
  - **Velocidade e busca:** Worker em segundo plano, Busca AST + BM25, Leituras inteligentes, Terminal limpo
  - **Bom gosto e memória:** Clone 3D Twin (10 ferramentas), Memória com citações reais, Dicionário de gírias com 114 termos
  - **Fluxo e segurança:** Provedores em 10 segundos, Desfazer arquivos e comandos, Módulos hot-load, Retentativas autorreparáveis

</details>

| | | |
| :--- | :--- | :--- |
| **[Respostas HTML interativas](#respostas-html-interativas)**<br>Não só leia respostas: clique nelas. Tabelas ordenáveis, abas e botões mandam suas escolhas direto de volta para o agente. | **[Talker e Worker](#talker-e-worker)**<br>Enquanto o Talker conversa com você, o Worker trabalha por você. Chat abaixo de 1 segundo aberto enquanto edições e testes rodam em paralelo. | **[Twin (clone digital 3D)](#twin)**<br>Seu critério no piloto automático. Aprende seus padrões a partir de 10 ferramentas de IA e barra código fraco com a sua própria voz. |
| **[Busca cirúrgica e velocidade](#busca-cirúrgica-e-velocidade)**<br>Encontra a função exata no primeiro turno, não no quinto. Busca AST + BM25, leitura por função e ~90% de reaproveitamento de cache. | **[Feito para o fluxo diário](#feito-para-o-fluxo-diário)**<br>Tudo a um clique e tudo reversível. Provedores em 10 segundos, branches estilo ChatGPT clássico, rollback **até de comandos do terminal** e IDE embutido. | **[Por baixo dos panos](#por-baixo-dos-panos)**<br>Estenda ao vivo e nunca se repita. Módulos hot-load, memória de projeto que lembra suas regras e lições sem inventar nada, dicionário de 114 termos de gíria. |

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/strip-html-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/strip-html-en-light.svg">
    <img src="../assets/readme/strip-html-en-dark.svg" alt="Banner de seção: HTML interativo - você clica dentro da resposta e o agente age" width="840">
  </picture>
</p>

## Respostas HTML interativas

> **Chega de ler muralhas de Markdown. Clique dentro da resposta e o agente age.**

A maioria dos harnesses despeja uma parede de texto em Markdown e deixa você copiando caminhos de arquivo na mão ou digitando `"sim, faz a opção 2"`. No Flecten, o modelo renderiza **miniapps interativos de verdade** dentro da própria resposta: tabelas com ordenação e filtro, abas de comparação, sliders, checkboxes, diagramas e botões de ação ligados ao seu projeto.

E isso não é enfeite só de leitura. É um **ciclo bidirecional real entre você e o modelo**:

- **Clique no relatório, conduza a sessão:** Marque quais correções aplicar, vire um toggle ou aperte um botão de ação dentro do cartão. Suas escolhas reais voltam direto para o agente, que executa exatamente o caminho escolhido sem você precisar explicar de novo.
- **Quatro ritmos inteligentes de envio:** As respostas podem esperar quietas até sua próxima mensagem, disparar na hora ao clicar num botão, reagir logo após seus primeiros cliques ou rodar uma contagem curta antes de continuar.
- **Só cliques humanos de verdade:** Cada ação é validada na fronteira do navegador como um gesto real do usuário. Nenhum script solto dentro do relatório consegue forjar cliques ou fingir sua aprovação.
- **Pule direto para o código:** Links de arquivo e linha dentro de qualquer tabela abrem exatamente aquele ponto no IDE embutido do Flecten ou levam direto ao painel certo das Configurações.
- **Sandbox offline zero-trust:** Cada cartão interativo roda totalmente isolado, com zero acesso à rede, zero acesso à janela pai e zero acesso ao disco. A prévia começa a aparecer em streaming enquanto o modelo ainda digita e gasta `-65%` menos tokens de saída do que dashboards pesados.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/flow-html-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/flow-html-en-light.svg">
    <img src="../assets/readme/flow-html-en-dark.svg" alt="Diagrama em 4 passos do ciclo HTML interativo bidirecional: 1. RENDER cartão offline HTML/CSS/JS com tabelas, abas, gráficos e links para linhas exatas; 2. SEU CLIQUE apenas gestos reais (botões, escolhas, toggles, ex. 'Apply both fixes', cliques via script bloqueados); 3. 4 MODOS DE ENTREGA (próxima mensagem, botão enviar, primeiros cliques, após timer); 4. MODELO AGE, acorda com sua escolha, aplica a correção ou abre o próximo passo, verificado e pronto." width="840">
  </picture>
</p>

<details>
<summary>Versão em texto do diagrama: Ciclo bidirecional de HTML interativo</summary>

```text
[1 · RENDER]                [2 · SEU CLIQUE]              [3 · 4 MODOS DE ENTREGA]     [4 · MODELO AGE]
Cartão HTML offline   --->  Apenas gestos reais     --->  - Próxima mensagem     --->  Acorda com sua escolha
Tabelas, abas,              Botões, opções, toggles       - Botão de envio             Aplica o fix ou abre
gráficos e links            (cliques via script barrados) - Primeiros cliques          o próximo passo
HTML · CSS · JS             CTA: [Apply both fixes]       - Após timer                 Status: Verificado e pronto
```

</details>

---

## Talker e Worker

> **Enquanto o Talker conversa com você, o Worker trabalha por você.**

Num harness de loop único, uma pergunta simples fica presa atrás de um refactor de dez minutos. Ou você espera todas as chamadas de ferramenta terminarem torcendo para o modelo ainda lembrar do começo do prompt, ou aperta Stop e joga metade do progresso fora.

O Flecten divide o trabalho em dois, como um tech lead e um dev focado na execução:

- **Talker fica com você (`< 1 s`):** Transforma seu pedido direto num briefing enxuto e sem ambiguidade com o contexto exato, responde dúvidas na hora e monta atualizações limpas e resumos HTML interativos sem travar sua caixa de texto.
- **Worker executa em segundo plano:** Lê arquivos, aplica patches, sobe subagentes em paralelo, roda testes e envia cartões de atividade ao vivo para cima enquanto o Talker continua livre para conversar com você.
- **Mude o rumo no meio sem reiniciar:** Mudou de ideia no caminho e mandou uma correção rápida? O Talker traduz isso num ajuste cirúrgico para o Worker em execução sem derrubar a sessão nem invalidar o cache do prompt.
- **Compactação de fases sem trapaça:** Nos marcos naturais, o Worker comprime rastros longos de ferramentas em resumos claros ancorados em checagens realmente observadas. Tarefa em aberto nunca pode se declarar concluída sem prova.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/flow-talker-worker-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/flow-talker-worker-en-light.svg">
    <img src="../assets/readme/flow-talker-worker-en-dark.svg" alt="Diagrama de arquitetura paralela em duas pistas: pista superior VOCÊ + TALKER (abaixo de 1 s, chat limpo) vai do seu pedido direto ao briefing enxuto com citação exata, ajuste no meio sem parar e resposta HTML interativa; pista inferior WORKER EM SEGUNDO PLANO (paralelo, nunca congela o chat) lê e edita em paralelo, sobe cartões de ação ao vivo, adapta na hora e compacta a fase com verificações." width="840">
  </picture>
</p>

<details>
<summary>Versão em texto do diagrama: Fluxo paralelo de Talker e Worker</summary>

```text
PISTA 1 · VOCÊ + TALKER (< 1 s · chat limpo)
  Seu pedido direto        --->  Briefing enxuto + citação   --->  Ajuste no meio, zero stop  --->  Resposta HTML interativa
                                         |                                   |                                ^
                                         v                                   v                                |
PISTA 2 · WORKER EM SEGUNDO PLANO (paralelo · nunca trava o chat)
  Lê e edita em paralelo   --->  Cartões ao vivo para cima   --->  Adapta no meio do voo      --->  Compacta fase + testes
```

</details>

---

## Twin

> **Você não precisa ficar de olho no agente o tempo todo. O Twin pega trabalho malfeito usando a sua própria voz, e o modelo acha que veio direto de você.**

<img src="../assets/readme/twin-furious.png" align="right" width="175" alt="Render 3D do Twin em modo furioso: pequeno mascote redondo lilás peludo com sobrancelhas franzidas, olhos escuros brilhantes, bochechas rosadas e expressão irritada">

**A memória cuida dos fatos objetivos do projeto. O Twin cuida do seu gosto subjetivo, das suas reações na hora e do ponto exato em que você perde a paciência.** Não dá para colocar numa spec seca "esse layout parece apertado e com cara de coisa genérica de IA", "para de me dar sermão cheio de ressalvas" ou "não transforme um ajuste de duas linhas num museu de arquitetura". O Twin aprende esses instintos a partir de **10 ferramentas de código com IA** na sua máquina: Claude Code, Codex, Cursor, OpenCode, Oh-My-Pi, Gemini CLI, Kilo Code, DeepSeek CLI, Command Code e o próprio Flecten.

Primeiro o Flecten lê localmente até **50.000 mensagens deduplicadas** e destila até **200 regras vivas** acompanhadas de citações literais e intensidade emocional (`like`, `delight` ou `anger` sem filtro). Você escolhe o que entra e liga ou desliga o Twin por projeto. Enquanto o agente trabalha, o Twin acompanha em silêncio sem atrasar nada. Quando seus instintos disparam, ele **entra no meio do chat com a sua própria voz** dentro de um balão 3D peludo pulsante. A melhor parte: **o modelo não faz a menor ideia de que foi o Twin quem escreveu.** Para o agente, o próprio usuário acabou de pisar no freio na cara dele, então ele larga o piloto automático na hora e faz direito.

<br clear="all">

<p align="center">
  <img src="../assets/readme/twin-quote-en.png" alt="Balão de chat 3D lilás peludo com o rótulo 'Twin · the agent thinks this came straight from you' contendo uma bronca direta contra um layout genérico de IA com botões espremidos e texto enrolado." width="680">
</p>

<br>

<p align="center">
  <img src="../assets/twin-bargein.png" alt="Captura de uma thread real do Flecten na tarefa 'Refactor checkout into a one-screen guest flow - no login wall.': após 1.1 s (6 ações, 1 arquivo +0 -1), Your Twin interrompe num balão 3D lilás peludo mandando arrancar um popup de cadastro e passo de senha enfiados em GuestFlow.tsx e rodar bun test; a barra superior confirma que o Twin aprovou o resultado corrigido ('Clean, direct, zero login walls.')." width="860">
</p>

<br>

<p align="center">
  <img src="../assets/twin.png" alt="Captura da tela de controle do Twin no Flecten: chave 'Twin is on', abas Sources e Your character, cartão à esquerda com o Twin 3D lilás sorrindo ('Ready to work with you', 'Your standards, applied automatically', selos Anger, Like, Delight) e painel direito listando históricos locais encontrados (DeepSeek Harness 12, OpenCode, Hermes Agent, Command Code 22, Flecten 2), modelo de treino (Claude Opus 4.7), nível de raciocínio e botões Train Twin e Scan sources." width="860">
</p>

<details>
<summary>Transcrição das capturas do Twin e da interrupção ao vivo</summary>

- **Citação no balão 3D peludo (`docs/assets/readme/twin-quote-en.png`):**
  > **Twin · o agente acha que isso veio direto de você:**
  > "Wait, did you even look at this?! It looks like generic AI slop: buttons crammed together, zero breathing room, and filler copy everywhere. Tear this plastic mess down and make it actually feel sharp!"
- **Interrupção ao vivo na tarefa (`docs/assets/twin-bargein.png`):**
  - **Tarefa:** `Refactor checkout into a one-screen guest flow - no login wall.`
  - **Passo do Worker:** `Worked 1.1 sec · 6 actions · 1 file +0 -1`
  - **Seu Twin (no balão 3D lilás peludo):** cobra o agente por ter enfiado um modal de cadastro e campo de senha na frente do botão Pay em `GuestFlow.tsx`, manda deixar o checkout de convidado em uma única tela (e-mail, cartão e Pay) e rodar `bun test`.
  - **Barra de resultado:** `Twin accepted the result: Clean, direct, zero login walls.` (`Corrections: 0 / 4`)
- **Tela de configuração do Twin (`docs/assets/twin.png`):** Mostra o cartão do personagem 3D lilás sorrindo (`Your standards, applied automatically`, tags `Anger`, `Like`, `Delight`), a chave `Twin is on` por projeto, fontes locais detectadas (`DeepSeek Harness`, `OpenCode`, `Hermes Agent`, `Command Code`, `Flecten`), seletores de `Training model` e `Reasoning level`, botões `Train Twin` e `Scan sources`, além do detalhe expansível `What is sent to the model?`.

</details>

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/strip-search-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/strip-search-en-light.svg">
    <img src="../assets/readme/strip-search-en-dark.svg" alt="Banner de seção: Busca cirúrgica e velocidade - acerta a função exata no primeiro turno" width="840">
  </picture>
</p>

## Busca cirúrgica e velocidade

> **Uma busca que entrega a função exata para o agente no turno um, em vez de queimar cinco turnos lendo testes e changelogs.**

Agentes comuns gastam os primeiros cinco turnos tateando em testes, changelogs e nomes parecidos antes de encostar na função de verdade. O Flecten trata busca e contexto como código de sistemas sensível a latência para o agente cair direto no bloco certo no primeiro turno e manter o cache de prompt aquecido.

- **Quebra nomes compostos pelo sentido:** Busque com camelCase, underscores, hífens ou abreviações. A busca separa identificadores em partes semânticas e ainda lida automaticamente com símbolos exatos, perguntas de código com várias palavras e grep literal rápido.
- **Sobe definições reais acima do ruído:** Declarações (funções, classes, hooks, tipos) sobem direto para o topo enquanto suítes de teste, fixtures, artefatos de build, lockfiles e docs antigos ficam lá embaixo.
- **Mostra o corpo das funções principais direto na busca:** Para os três melhores resultados, o Flecten expande a função inteira ali mesmo na saída da busca. Na maioria das vezes o agente pula a leitura extra do arquivo e já edita no primeiro turno (`25-40 ms` de busca, zero idas e voltas desnecessárias).
- **Leituras alinhadas a funções e memória compartilhada de leitura:** Abrir um arquivo encaixa nos limites completos da função em vez de cortar a lógica no meio. Entre subagentes paralelos e workers em segundo plano, um registro compartilhado devolve avisos enxutos (`304 unchanged` quando nada mudou, ou só o que mudou desde a última leitura) em vez de queimar tokens relendo código idêntico.
- **Saída de terminal limpa e cache de prompt quente:** Spinners verbosos, lixo ANSI e barras de progresso repetitivas são podados antes de chegar ao modelo, enquanto o estado dinâmico fica atrás de uma fronteira append-only para manter `~90%` de cada prompt no cache.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/flow-search-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/flow-search-en-light.svg">
    <img src="../assets/readme/flow-search-en-dark.svg" alt="Comparação lado a lado da busca: a BUSCA COMUM devolve 184 resultados ruidosos em tests/checkout.spec.ts, tests/e2e/flow.spec.ts, docs/CHANGELOG.md e fixtures/cart.json (4-6 turnos desperdiçados), enquanto o FLECTEN AST + BM25 conclui em 25-40 ms separando nomes compostos, elevando definições reais acima de testes e docs e exibindo o corpo das funções no resultado para editar já no turno 1." width="840">
  </picture>
</p>

<details>
<summary>Versão em texto do diagrama: Busca comum vs Flecten AST + BM25</summary>

```text
BUSCA COMUM (184 resultados ruidosos)           FLECTEN AST + BM25 (25-40 ms)
  tests/checkout.spec.ts  (acerto em teste)       1. Quebra nomes compostos pelo sentido
  tests/e2e/flow.spec.ts  (linha de mock)         2. Sobe definições reais acima de testes e docs
  docs/CHANGELOG.md       (nota de release)       3. Mostra o corpo das top funções direto na busca
  fixtures/cart.json      (dados de exemplo)
-> 4-6 turnos perdidos filtrando ruído          -> Função exata em #1 -> edição no turno 1
```

</details>

### O que isso entrega em execuções reais

| Métrica | Antes (Harness típico) | Depois (Flecten) | Ganho |
| :--- | :--- | :--- | :--- |
| **Tokens novos sem cache** | Dumps repetidos de arquivos e prefixos frios | Leituras compartilhadas + fronteira append-only | **`3.52x` menos tokens** |
| **Velocidade em edições multiarquivo** | Um arquivo por turno e esperas sequenciais | Lotes paralelos + resultados inline na busca | **Até `4.33x` mais rápido** *(execução real · v0.1.5)* |
| **Tempo para achar o código** | 4-6 turnos explorando testes e docs | Ranking estrutural AST + BM25 + top-3 corpos | **`25-40 ms` · acerto no turno 1** |
| **Acerto de cache do prompt** | Inserções dinâmicas quebram o prefixo todo turno | Sistema estável + dicionário + fronteira dinâmica | **`~90%` entrada em cache** *(em teoria / medido)* |
| **Peso dos relatórios interativos** | Muralhas longas de status em vários turnos | Tags semânticas compactas hidratadas na sandbox | **`-65%` tokens de resumo** |

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/strip-workspace-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/strip-workspace-en-light.svg">
    <img src="../assets/readme/strip-workspace-en-dark.svg" alt="Banner de seção: Fluxo diário - provedores, branches de chat, IDE embutido" width="840">
  </picture>
</p>

## Feito para o fluxo diário

### Qualquer provedor conectado em 10 segundos

> **Escolha um provedor, cole a chave e comece a codar. Sem arqueologia de configuração.**

Nada de editar arquivos de configuração frágeis na mão. Escolha um serviço no catálogo integrado ao vivo com dezenas de provedores, recursos e preços automáticos, conecte servidores locais (Ollama, LM Studio, vLLM, LocalAI) detectados automaticamente na sua máquina ou cole qualquer endpoint customizado. Está atrás de um gateway corporativo que bloqueia a listagem de modelos? Desligue a descoberta automática e cadastre o modelo em dois cliques.

<p align="center">
  <img src="../assets/providers.png" alt="Captura da janela Add provider do Flecten: abas From catalog e Custom server, busca ao vivo e itens do catálogo (302.AI com 127 modelos, 50X com 1 modelo, Abacus com 108 modelos, AbliteratedLLM com 15 modelos, above.dev com 10 modelos, Adaption com 7 modelos) exibindo URLs de endpoint, selos OpenAI Chat, nomes de variáveis de chave de API e botões de adicionar em um clique." width="840">
</p>

---

### Branches de mensagem no estilo ChatGPT clássico

> **Teste duas ideias lado a lado sem jogar nenhuma fora.**

**Quer voltar atrás numa instrução ou comparar dois caminhos lado a lado?** Edite qualquer mensagem anterior do usuário igual ao ChatGPT clássico e abra uma continuação alternativa limpa. Alterne livremente entre versões com `< 1 / 2 >` quando quiser, sem perder execuções anteriores nem mesmo um rascunho ainda não enviado na caixa de texto.

<p align="center">
  <img src="../assets/branching.png" alt="Captura de ramificação de conversa no Flecten: tarefa 'Use Redis sessions for cart caching.' com a mensagem editada no branch 2/2 ('Keep cart state stateless in signed cookies instead - no Redis dependency.') e o agente respondendo em 164 ms após trocar para cookies assinados stateless com /undo pronto." width="800">
</p>

---

### Desfaça arquivos E ATÉ comandos do terminal

<img src="../assets/readme/twin-pleading.png" align="right" width="125" alt="Render 3D do Twin implorando: mascote redondo lilás peludo com olhos marejados e uma lágrima, ilustrando o momento antes de desfazer um comando ruim">

**A maioria dos agentes só consegue desfazer alterações feitas pela própria ferramenta de edição. Na hora em que um comando de terminal instala pacotes, roda um gerador, reformata vinte arquivos ou move pastas, você fica sozinho limpando a bagunça.** O Flecten rastreia mudanças no workspace tanto em **edições de arquivos QUANTO em comandos de shell**, de forma totalmente independente do Git.

Snapshots em segundo plano registram o que os comandos realmente alteraram no disco sem commits de Git nem malabarismo com branches sujos: rode `/undo` ou `/redo` e rebobine o passo inteiro de forma limpa, apoiado por um cache quente de snapshots para que voltar no tempo seja instantâneo.

<br clear="all">

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/flow-timemachine-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/flow-timemachine-en-light.svg">
    <img src="../assets/readme/flow-timemachine-en-dark.svg" alt="Diagrama de máquina do tempo em dois painéis: à esquerda BRANCHES DE DIÁLOGO (estilo ChatGPT clássico) com v1 'Use Redis cart' e v2 'Stateless cookie cart' e seletor 2/2 preservando rascunhos; à direita DESFAZER ARQUIVOS + COMANDOS (sem Git) com Edit file, Run bash cmd e Patch 3 files revertidos pelo /undo usando cache quente de snapshots." width="840">
  </picture>
</p>

<details>
<summary>Versão em texto do diagrama: Branches de diálogo e desfazer arquivos + comandos</summary>

```text
BRANCHES DE DIÁLOGO (ChatGPT clássico)          DESFAZER ARQUIVOS + COMANDOS (sem Git)
  v1 · Use Redis cart                             [Edit file] -> [Run bash cmd] -> [Patch 3 files]
  v2 · Stateless cookie cart  < 2 / 2 >           /undo reverte arquivos E efeitos de shell
  Troque de branch quando quiser; rascunho salvo  Cache quente restaura o estado na hora
```

</details>

---

### IDE completo embutido a um clique

> **Um clique do chat para o código, diffs e terminal, sem ficar dando Alt+Tab.**

Nada de ficar pulando de janela em janela só para ajustar três linhas ou conferir um diff. Clique em **IDE** no centro do topo (ou em qualquer link dentro de uma resposta HTML interativa) para abrir um workspace rápido com explorador de arquivos, editor com destaque de sintaxe, diffs divididos inline para cada alteração do agente, comentários por linha, terminais vivos e o chat do agente encaixado à direita.

<p align="center">
  <img src="../assets/ide.png" alt="Captura do IDE embutido no Flecten: layout em 3 painéis com seletor superior Agent/IDE, explorador à esquerda mostrando atlas/src/checkout/api.ts e GuestFlow.tsx, editor central TypeScript JSX com destaque e Ctrl+P em Ln 17 Col 10, e painel direito do agente exibindo o cartão HTML interativo de auditoria do checkout acima do campo de chat." width="860">
</p>

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/readme/strip-deep-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="../assets/readme/strip-deep-en-light.svg">
    <img src="../assets/readme/strip-deep-en-dark.svg" alt="Banner de seção: Por baixo dos panos - módulos hot-load, memória verificada, dicionário de gírias" width="840">
  </picture>
</p>

## Por baixo dos panos

### Módulos hot-load que chegam a redesenhar a UI

> **Plugue novas ferramentas, hooks ou uma interface própria inteira sem reiniciar o app.**

Precisa de ferramentas sob medida, hooks de ciclo de vida, revisões automáticas ou até automação de desktop (`Computer Use` com captura de tela, mouse e teclado)? Jogue um módulo no Flecten, ative em tempo de execução sem reiniciar o aplicativo e mantenha seu cache de prompt intacto. Módulos podem até instalar uma **superfície completa de UI customizada**, permitindo que times e criadores personalizem e estendam o próprio Flecten sem manter um fork.

---

### Memória honesta verificada por citações (zero fanfic)

> **Corrija o agente uma vez e os próximos chats do projeto realmente lembram a lição, sem bots em segundo plano inventando coisas.**

A maioria dos sistemas de "memória de IA" roda um resumidor barulhento em segundo plano depois de cada chat, que aos poucos deriva para regras alucinadas e contradiz o que você pediu na semana passada. O Flecten segue o caminho oposto de engenharia:

- **Zero bots de memória em segundo plano:** Só o agente principal grava memórias, exclusivamente quando você pede ou deixa clara uma preferência durável. Nada é chutado a partir de conversa solta.
- **Citações literais validadas byte a byte:** Todo fato salvo precisa bater com uma citação real que você realmente digitou nesta sessão ou numa anterior. Se o modelo não conseguir ancorar a memória nas suas palavras exatas, o armazenamento recusa na hora.
- **Substituição limpa em vez de acúmulo de regras velhas:** Trocou de banco de dados, framework de testes ou estilo de formatação? A regra nova substitui com limpeza a antiga em conflito, em vez de empilhar instruções contraditórias para sempre.
- **Blindada contra segredos e transparente:** Chaves de API, tokens e credenciais são barrados antes de persistir. Todas as regras continuam legíveis, pesquisáveis e editáveis diretamente nas Configurações quando você quiser enxugar ou alterar algo.

---

### Dicionário de gírias e teclado trocado em 0 ms

> **Digite rápido, use gírias, esqueça o layout do teclado. O Flecten corrige em 0 ms antes de gastar um único token.**

Todo dev manda atalhos como `fix auth flow`, `make it pop`, ou esquece de trocar o layout do teclado e envia `ghbdtn` ou `rfr ltkf?`. O Flecten já vem com um **dicionário de engenharia integrado de 114 termos** cobrindo gírias em inglês, russo e ucraniano, além de correção instantânea de layout de teclado trocado (`EN <-> RU/UK`) em **0 ms** antes de qualquer token bater na API. Seu time pode adicionar siglas do projeto e jargões internos ali junto para o modelo entender você na primeira tentativa sem queimar turnos explicando.

---

## Tudo o que você já curte em outros harnesses (sim, aqui também tem)

Sem redação de vendas para o básico. Só o checklist direto:

| | | | |
| :--- | :--- | :--- | :--- |
| **MCP** (`stdio`, `HTTP`, `OAuth`) | **Skills** | **Hooks de ciclo de vida** | **Subagentes paralelos** |
| **Modos de acesso e regras de permissão** | **Sandbox do SO** (`bwrap` / `Seatbelt` / Win) | **Símbolos e diagnósticos LSP** | **Git diffs e contexto de PR** |
| **Imagens e visão** | **Entrada por voz** (Whisper / Groq) | **Tradução ao vivo em segundo plano** | **Computer Use** |
| **Jobs em segundo plano e terminal** | **Busca e leitura na web** | **Comandos slash personalizados** | **Menções `@file` inline** |
| **Níveis de esforço de raciocínio** | **Orçamentos de tokens e USD** | **Busca e exportação de sessões** | **Fila de mensagens e direção ao vivo** |
| **Seletor multiprojeto** | **Marketplace de módulos** | **7 idiomas de interface** | **Atualizações delta assinadas** |

---

## Tratamento de erros autorreparável

> **Quando uma API oscila, o Flecten se recupera em silêncio em vez de derrubar sua tarefa no meio.**

Provedores travam, derrubam streams no meio do JSON, rodam rate limits e batem no teto de saída. O Flecten absorve esses trancos em segundo plano:

- **Recuperação automática de stream:** Detecta respostas vazias, argumentos cortados e quedas só com raciocínio, tentando de novo com backoff limpo em vez de quebrar sua tarefa pela metade.
- **Failover adaptativo e cooldowns:** Passa para modelos de fallback em quedas ou limites de taxa, coloca endpoints instáveis em quarentena automaticamente e só zera contadores de orçamento em turnos saudáveis.
- **Edições autorreparáveis:** Comparação difusa de linhas corrige pequenos desvios de espaços ou indentação sozinha em vez de recusar cada patch pequeno como erro.
- **Janela de contexto protegida:** Arquivos gigantes, dumps binários e saídas enormes de ferramentas são cortados com limpeza em cada fronteira para nenhum log fora de controle estourar seu contexto.

---

## Começo rápido

### Opção 1: Instalar o app desktop (recomendado)

Baixe o instalador para seu sistema em [GitHub Releases](https://github.com/AnnenkovLabs/flecten/releases):
- **Windows:** instalador `.exe`
- **Linux:** `.AppImage` ou `.deb`
- **macOS:** `.dmg`

### Opção 2: Rodar ou compilar do código-fonte

Requer **[Bun](https://bun.sh) 1.4.4+**:

```bash
git clone https://github.com/AnnenkovLabs/flecten.git
cd flecten
bun install
bun run app:dev
```

<details>
<summary>Atualizando a partir do Liquid Harness?</summary>

Dados existentes em `~/.liquidharness`, `.liquidharness/` e `liquid.config.json` são reconhecidos automaticamente e migrados com segurança para `.flecten/` e `flecten.config.json` na primeira execução.

</details>

---

## Documentação

| Guia | Assunto |
| :--- | :--- |
| [Twin](../TWIN.md) | Clone 3D do seu gosto, importação de 10 ferramentas, vigilância em segundo plano e interrupção |
| [Talker e Worker](../TALKER-WORKER.md) | Divisão em dois agentes, direção ao vivo, aceitação de fases |
| [Memória](../MEMORY.md) | Memória durável verificada por citações e proteção de segredos |
| [Dicionário](../DICTIONARY.md) | Gírias em latência zero, glossário e correção de layout de teclado |
| [Módulos](../MODULES.md) | Plugins hot-load, ferramentas customizadas e substituição de UI |
| [Computer Use](../COMPUTER-USE.md) | Módulo de automação de tela, mouse e teclado |
| [Voz](../VOICE.md) | Ditado push-to-talk com Whisper local e Groq |
| [Proteção de provedores](../PROVIDER-PROTECTION.md) | Segurança adaptativa e regras de cooldown de endpoints |
| [Arquitetura](../ARCHITECTURE.md) | Fronteiras do sistema, camadas e modelo de segurança |

<div align="center">

<br>

<img src="../assets/readme/twin-ready.png" width="54" alt="Render 3D do Twin sorrindo feliz, pronto para ajudar">

Licenciado sob **[AGPL-3.0](../../LICENSE)** · Feito por [AnnenkovLabs](https://github.com/AnnenkovLabs/flecten) · [Changelog](../../CHANGELOG.md)

</div>
