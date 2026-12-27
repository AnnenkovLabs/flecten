# Flecten 0.3.1

27 de dezembro de 2026 · Beta

Esta versão é basicamente de consertos. Corrigimos mais de 500 problemas, começando pelo que você reportou aqui e no Telegram.

### Novidades

- **O agente assiste vídeo e escuta áudio.** Antes, um MP4 anexado chegava ao modelo como "Binary file", o `read` se recusava a abrir e o agente tinha que extrair os quadros na mão. A nova ferramenta `media_read` entrega exatamente os quadros e o som que ele pede, de forma nativa pela OpenAI Responses API. Um modelo que não consegue ouvir é avisado e procura outro caminho. Precisa do FFmpeg.
- **O tema Flexure está pronto.** Só a seção Agente seguia o tema, o espaçamento estava errado em todo canto, os botões escorregavam para baixo do cabeçalho e a caixa de mensagem no Lines estava completamente quebrada. Agora uma única barra lateral e um único visual cobrem também o IDE, o Atlas e o Lines, e os chats antigos se recolhem em `Resolvidos` lá embaixo.
- **Uma paleta `Escuro` com as cores do T3 Code.** Funciona em todos os temas. De quebra, consertamos as paletas claras: o editor de código continuava escuro com texto quase invisível, os preenchimentos ao passar o mouse não apareciam e os logos do GPT e do Grok eram branco no branco.
- **Os diagramas Mermaid parecem desenhados à mão, como no Excalidraw.** Mesma fonte, hachura e cores, em paletas claras e escuras.

### Correções

- **Um comando aprovado não estoura mais o tempo na hora.** No `batch_exec`, o relógio continuava rodando enquanto o pedido de permissão estava aberto, então se você respondesse tarde, a chamada aprovada parava imediatamente. Agora o tempo só conta enquanto o trabalho roda.
- **"The file must be read in this session" não atrapalha mais.** A regra de ler antes de editar funcionava mal: recusava edições em arquivos que o agente tinha acabado de ver pelo `bash` ou pelo `grep`. Agora a edição passa quando o texto substituído aparece em exatamente um lugar, e um `write` recusado já devolve o arquivo atual.
- **Colar no terminal funciona.** Nem o `Ctrl+V` nem o menu do botão direito colavam nada. As sequências de escape agora também são removidas do texto colado, para que um trecho copiado não consiga rodar sozinho.
- **O chat não dá mais solavancos quando o agente chama uma ferramenta.** A tela podia tremer por até três segundos, por exemplo durante uma busca de arquivos. Agora as linhas novas entram deslizando e a visualização fica no lugar.
- **As imagens que você solta aparecem.** Uma foto arrastada do Telegram era anexada, mas nada na tela avisava, e um tester adicionou a mesma foto dez vezes. Agora você pode soltar arquivos em qualquer lugar do chat, vê onde eles vão cair e a miniatura aparece na hora. Um arquivo solto duas vezes é destacado, não adicionado de novo.
- **Os provedores não aparecem nem somem mais sozinhos.** Uma instalação nova listava onze provedores que ninguém tinha adicionado, e os comandos executados pelo agente herdavam variáveis internas do Flecten e podiam sobrescrever suas configurações. Agora a lista começa vazia, com uma tela clara para conectar um modelo.
- **O Flamewake espera até ser configurado.** A ativação era salva antes de você escolher um modelo, então uma configuração que você fechava voltava a cada inicialização, e quando a janela dele não podia ser desenhada, só o log sabia. Agora ele só inicia junto com o Flecten quando já tem um modelo, e o app avisa quando não consegue desenhar. ([#31](https://github.com/AnnenkovLabs/flecten/issues/31))
- **Os pedidos de servidores MCP voltaram a aparecer.** Se você estava na aba do navegador ou do terminal, o card ficava escondido dentro do chat, e a chamada desistia em silêncio depois de dez minutos. Agora o card abre por cima da janela quando o chat não está na tela.
- **O projeto de outra pessoa não consegue mais rodar código quando você o abre.** Configurações do Git, uma pasta `.flecten` preparada ou um servidor TypeScript trocado dentro de um projeto podiam iniciar um programa antes de você decidir confiar na pasta. Agora nada do projeto inicia antes disso.
- **Os comandos do agente não veem mais suas senhas.** No sandbox do Linux, um comando conseguia ler seu login do GitHub, chaves GPG, arquivos `.env` aninhados e as chaves do próprio Flecten, além de alcançar o Docker e os serviços do sistema. Tudo isso foi fechado, e `docker`, `gh` e `git push` perguntam uma vez por pasta.
- **O trabalho não salvo sobrevive.** As edições no editor se perdiam quando você clicava numa notificação ou num link de chat, e um print num rascunho sumia depois de reiniciar. Agora os dois ficam, e as edições não salvas voltam até depois de um crash.

<details>
<summary>Mais correções (373)</summary>

#### Chat

- O aviso sobre trocar de modelo agora diz que o cache é zerado e a próxima mensagem custa mais, em vez de "o novo modelo vai ler o chat inteiro de novo".
- Uma mensagem que não pôde ser enviada volta para o campo de texto com os anexos.
- Uma mensagem na fila espera enquanto você a edita, em vez de sair com o texto antigo.
- Uma resposta digitada pela metade para a pergunta do agente sobrevive à troca de chat.
- Um arquivo que ainda está sendo enviado não cai mais no rascunho do próximo chat.
- Uma resposta cortada por um erro ou uma parada forçada continua no chat depois de reiniciar.
- Um chat com mais de cem imagens continua funcionando: as mais antigas ficam de fora da requisição.
- Respostas longas deixam a janela menos lenta enquanto estão sendo escritas.
- `Copiar resposta` também copia o card de resumo.
- O Markdown aparece certo: dois `~` simples não riscam mais o texto, `<br>` funciona em tabelas, o negrito funciona ao lado de caracteres chineses e japoneses, e os sinais nas fórmulas são mantidos.
- Árabe e hebraico são escritos da direita para a esquerda.
- Imagens do projeto aparecem nas respostas, links de e-mail e telefone abrem, e o tooltip de um link mostra o endereço real.
- Você pode copiar um bloco de código enquanto ele ainda está crescendo, e um diagrama inacabado não pisca mais um erro.
- O texto depois de um card de resumo não some mais, e as abas dentro de um card mantêm o estado quando você rola para longe.
- Links para outros aplicativos, como `vscode://`, agora mostram o endereço depois do texto para você poder copiar.
- Um link solto seguido de pontuação chinesa ou japonesa não engole mais o texto que vem depois.
- Um card de resumo sem nenhum texto comum não fica mais como um espaço vazio.
- Citar uma tag `<summary>` no meio de uma frase não transforma mais o resto da resposta num card.
- As notas de rodapé aparecem como foram escritas, e `[^1]` não vira mais um link errado.
- Uma resposta que o parser de Markdown não consegue processar, como citações aninhadas em profundidade extrema, aparece como texto puro em vez de quebrar o chat.

#### Agente e subagentes

- Um agente não recebe mais "não mudou desde a última leitura" para um arquivo que só outro agente tinha lido.
- Uma leitura enviada logo depois de uma edição na mesma resposta devolve o conteúdo novo.
- Dois agentes editando o mesmo arquivo não apagam mais as alterações um do outro.
- Quando um subagente em segundo plano termina, o agente principal acorda e continua.
- Um chat que você parou não é reiniciado pelo agente que o conduz, e um chat que falhou não aparece mais como concluído.
- O número de subagentes e de tentativas de consertar um pull request é limitado, para não gastarem sem fim.
- Depois da compactação, o agente recebe de novo as instruções das subpastas e as skills ativas.
- `write` através de um link simbólico altera o arquivo por trás dele e mantém o link.
- O `grep` encontra finais de linha em arquivos com quebras de linha do Windows, e tanto o `grep` quanto o `glob` avisam quando uma busca foi cortada.
- Um arquivo de papel quebrado desativa só aquele papel, não o projeto inteiro.
- Um chat conduzido que respondeu mas deixou um servidor rodando agora avisa o agente principal depois de cinco minutos, em vez de ficar ocupado para sempre.
- O agente principal e os chats vizinhos agora veem os arquivos alterados pelos subagentes de outro chat.
- Um subagente que uma vez chamou uma ferramenta fora do seu papel não tem mais o relatório pronto transformado em falha.
- Quando um chat falha antes de ler uma mensagem de outro chat, o remetente agora fica sabendo.
- Definições em Rust com `pub(crate)` ou `pub(super)`, `pub const`, `const fn` e `export enum` do TypeScript são reconhecidas nos esboços de código e na ordenação da busca.
- Depois que um resultado grande de `read` é encurtado para caber, ler o arquivo de novo devolve o texto em vez de "sem mudanças desde a última leitura".
- O `grep` com look-around ou retrorreferências agora cita os arquivos com mais de 1 MB em que não procurou, em vez de pular em silêncio.
- Fora de um repositório Git, um `.gitignore` numa pasta acima não esconde mais seus arquivos da busca.
- Quando a saída do `grep` é cortada no meio, ela agora avisa que o `offset` não continua os mesmos resultados.
- A compactação não traz mais de volta arquivos inteiros dos quais o agente só tinha visto ocorrências do `grep`.
- A saída completa de uma chamada de ferramenta não é mais sobrescrita quando um provedor repete o ID da chamada.

#### Modelos e provedores

- Respostas concluídas de servidores que nunca enviam `[DONE]` não são mais pedidas uma segunda vez.
- Um modelo que pensa por mais de um minuto não é mais cortado e perguntado de novo.
- Trocar de provedor no meio de um chat não o quebra mais com assinaturas de raciocínio rejeitadas.
- Gemini 3 como fallback, Groq, Cerebras, Mistral e deployments do Azure com nomes próprios aceitam o histórico do chat.
- O Flecten usa o tamanho de contexto com que o Ollama ou o LM Studio realmente iniciaram o modelo, e um estouro no llama.cpp compacta o chat.
- As tags `<think>` de modelos locais podem ser movidas para o raciocínio com `compat.thinkTags`.
- Os custos incluem o preço maior de requisições longas e do cache de uma hora.
- As listas do Gemini e da Anthropic mostram até mil modelos, e uma duplicata não descarta mais a lista inteira.
- O login do ChatGPT passa pelo proxy do provedor, e uma renovação antecipada que falha não derruba mais uma conta que ainda é válida.
- Uma chave de API num cabeçalho personalizado não é repassada quando um servidor redireciona para outro host.
- Uma resposta vazia do assistente não é mais enviada em requisições `Chat Completions`, nas quais alguns provedores rejeitavam o chat em todas as mensagens seguintes.
- Pedaços desconhecidos num stream de `Chat Completions`, como quadros extras de custo ou partes sem texto, são ignorados em vez de derrubar a resposta inteira.
- Trocar para o Claude depois de chamadas de ferramenta de um modelo com ids como `functions.read:0` não faz mais a requisição ser rejeitada.
- Uma chamada de ferramenta que chega sem `id` de um servidor compatível agora é executada, em vez de encerrar o turno com erro.
- Depois de um `401`, o token do `auth.command` é buscado de novo para a próxima requisição, em vez de ser reutilizado até o fim do intervalo de renovação.
- Uma resposta do Gemini interrompida com `OTHER`, `LANGUAGE` ou um motivo desconhecido agora aparece como erro, não como resposta concluída.

#### Segurança

- Senhas dentro de endereços de banco de dados e mais tipos de chaves são mascaradas, e o texto comum depois de `token` ou `password` não é mais cortado.
- Arquivos `.env` e chaves que o Git não rastreia não são mais enviados ao modelo de revisão.
- O `web_fetch` recusa mais tipos de endereços que levam à sua rede local.
- Os três alertas abertos do CodeQL no nosso próprio código foram corrigidos: como as chaves aleatórias são criadas, como as interfaces de rede são listadas e como os nomes de logos são decodificados.
- Palavras e caminhos comuns das suas configurações não são mais tratados como segredos e mascarados.

#### Sandbox e comandos

- `npm install`, `cargo build` com uma dependência nova e outros gerenciadores de pacotes funcionam no sandbox: os caches deles eram somente leitura.
- O `nvidia-smi` e programas que calculam na placa de vídeo a enxergam.
- Builds grandes não são mais mortos por um limite de 64 processos: agora são 512.
- O `pkill` de um agente não consegue mais fechar seus programas nem o próprio Flecten, e o `pkill -f` não mata mais o próprio shell.
- O que o seu perfil de login imprime não vai mais parar no resultado de todo comando.
- A saída completa de uma tarefa em segundo plano é mantida, não só o último megabyte.
- Os comandos encontram o `bash` em sistemas sem `/bin/bash`, e no macOS enxergam as ferramentas instaladas na pasta pessoal.
- Quando o `bash` agrupa linhas repetidas na saída, o resultado agora informa o caminho do texto completo.
- No Linux, quando o `bwrap` está instalado mas não consegue iniciar, os comandos agora falham com uma explicação clara.
- No Linux, a memória compartilhada entre processos não é mais contada várias vezes, então grupos grandes de processos não são mortos à toa.
- No macOS, o app instalado pega o `PATH` do seu shell de login, então comandos e hooks do Git encontram ferramentas como o `node` do `nvm`.
- Quando um comando no sandbox cria um arquivo protegido que antes não existia, como `.mcp.json`, o resultado cita o arquivo.
- Comandos e terminais abertos a partir do AppImage no Linux não herdam mais as bibliotecas que vêm dentro dele.

#### Terminal

- `Ctrl+V` e `Ctrl+F` vão para programas em tela cheia como o `vim`; colar e buscar continuam em `Ctrl+Shift+V` e `Ctrl+Shift+F`.
- Emojis não deslocam mais a linha do cursor.
- Links criados por programas abrem, e um link quebrado em duas linhas abre inteiro.
- A busca encontra texto dividido por uma quebra de linha.
- `vim`, `tmux` e programas via SSH podem copiar para a sua área de transferência.
- `Option` digita caracteres especiais no macOS.
- Editar uma mensagem não fecha mais os terminais do chat.
- Uma aba de terminal reaberta com uma saída longa não começa mais no meio de uma linha ou de um código de cor.

#### Desfazer e histórico

- O desfazer traz de volta arquivos grandes, arquivos escondidos pelo `.gitignore` e arquivos em repositórios aninhados.
- Desfazer um comando não mexe no que outros mudaram nesse meio-tempo.
- `/undo` funciona depois de subagentes, volta mais quando repetido, e `/redo` lembra onde estava depois de recarregar.
- O desfazer também restaura as permissões de arquivo e remove as pastas vazias que um comando criou.
- Um link ou uma pasta no caminho não interrompe mais um desfazer pela metade.
- Não dá para reverter arquivos debaixo de um agente trabalhando, e o agente fica sabendo quais arquivos foram revertidos.
- O que não pode ser desfeito é nomeado em vez de passar em silêncio.
- Os snapshots de um projeto ocupam até 2 GiB, não o quanto quiserem.
- Editar um arquivo fora do projeto não tira mais o desfazer dos arquivos do projeto na mesma alteração.
- O painel de histórico agora mostra de qual outro chat veio um ponto de restauração.
- A restauração não vem mais com a opção de sobrescrever edições posteriores pré-selecionada, e se você escolher isso, o conteúdo atual é salvo antes.
- Restaurar o ponto de restauração de uma gravação interrompida não sobrescreve mais em silêncio as edições feitas depois.
- Desfazer comandos agora funciona em repositórios que usam SHA-256.
- Quando você abre uma subpasta de um repositório, os snapshots de comandos agora seguem as regras do `.gitignore` das pastas acima.
- Uma preparação que falhou ou um índice de snapshots danificado não desliga mais o desfazer de comandos até reiniciar.
- Arquivos listados no seu `core.excludesfile` ou no git ignore global não são mais copiados para os snapshots do desfazer.

#### Git e pull requests

- O push vai para a sua própria branch, não para aquela a partir da qual ela foi criada.
- Um commit com verificações demoradas não é mais cortado depois de 15 segundos: ele tem dez minutos.
- Trocar de branch e atualizar não sobrescrevem mais arquivos que o Git ignora.
- Chats, memória e chaves em `.flecten` não entram mais nos seus commits.
- A partir de um fork, o pull request abre no repositório original e o push vai para o fork.
- Pull requests funcionam com aliases de SSH.
- "Todas as verificações passaram" espera até que cada verificação tenha terminado de verdade.
- Quando o Git falha, você vê a mensagem dele em vez de "não há repositório aqui".
- O fetch em segundo plano não tenta mais a cada 45 segundos depois de um login que falhou e não atrapalha mais o seu `git pull`.
- Branches apagadas no servidor somem do menu.
- Um worktree com commits ou arquivos escritos pelo agente não é mais apagado, e aplicá-lo uma segunda vez não gera mais conflito.
- Um arquivo que está só parcialmente no stage é marcado antes de você fazer o commit.
- O checkout de um pull request na pasta do projeto é recusado enquanto houver uma tarefa rodando nela.
- Um `git worktree add` interrompido no meio agora é removido junto com a branch nova e informado como erro, em vez de passar por sucesso.
- Um chat cuja cópia em worktree foi apagada agora recusa mensagens até você remover a cópia da lista, em vez de escrever no projeto.
- O commit de uma cópia em worktree agora tem dez minutos em vez de 30 segundos, e uma falha ali não substitui mais o relatório do subagente.
- Um erro longo do Git, como o de um hook, agora mantém o começo e o fim, não só os últimos 600 caracteres.
- A lista de worktrees do agente agora diz quantos arquivos do `.worktreeinclude` passaram do limite e não foram copiados.
- Depois que a branch padrão é renomeada no servidor, clones antigos agora adotam o nome novo.
- Um template de pull request na raiz do repositório, ou em `docs/PULL_REQUEST_TEMPLATE.md`, agora é usado.
- Arquivos que você apaga na árvore de arquivos não conseguem mais entrar num commit a partir da lixeira do projeto.

#### Editor

- Quando um arquivo aberto mudou no disco, você pode comparar as duas versões lado a lado e pegar os trechos que precisa.
- Os servidores de linguagem sobrevivem a uma resposta lenta, leem o texto atual dos arquivos e esperam a indexação, em vez de responder "sem problemas".
- Os servidores Python usam o `.venv` do projeto, e os servidores iniciam para projetos numa subpasta.
- Submódulos e repositórios aninhados aparecem na árvore e na busca, e arquivos apagados saem da árvore.
- `Tab` segue a indentação do arquivo, com tabs de verdade num Makefile.
- A substituição no projeto funciona em projetos grandes e pula arquivos somente leitura, dizendo quais são.
- Diffs longos e listas de alterações avisam quando estão cortados.
- O cursor fica no lugar quando o agente altera o arquivo aberto, e um PDF ou vídeo aberto não recomeça mais.
- `Ctrl+Z` funciona em teclados AZERTY, e no macOS `Option` com as setas anda por palavras: voltar e avançar são `Control+-` e `Control+Shift+-`.
- `Ctrl` com clique abre links no código, e arquivos `.proto` têm destaque de sintaxe.
- O painel do Git atualiza depois que você salva, e a árvore de arquivos depois que você trabalha no terminal.
- Uma consulta SQLite lenta para depois de dez segundos.
- Arquivos abertos ao lado de um chat são lidos de novo quando você volta para a janela, então as edições feitas fora aparecem.
- Um servidor de linguagem que responde a uma requisição com erro não é mais reiniciado nem desligado.
- Num diff, uma linha removida que começa com dois hifens não aparece mais como cabeçalho.
- Ir dos resultados da busca para um arquivo CSV ou SVG agora mostra o trecho encontrado.
- A busca não lista mais três vezes um arquivo com conflitos de merge.
- Um arquivo com finais de linha misturados agora avisa que salvar vai gravar todas as linhas com `CRLF`.
- Digitar em arquivos grandes de JavaScript e TypeScript engasga menos: o símbolo sob o cursor é calculado depois de uma pequena pausa.

#### Atlas e quadros

- O agente não sobrescreve mais uma página que você mudou depois que ele leu, e as mudanças dele no seu canvas esperam o seu consentimento.
- O canvas tem desfazer com `Ctrl+Z`.
- A roda do mouse move o canvas e `Ctrl` com a roda dá zoom, os grupos se movem com o conteúdo e um canvas grande cabe na tela.
- Se uma página for apagada ou movida enquanto você digita, seu texto é salvo ao lado dela.
- Num conflito você vê as diferenças, e a versão que você descarta vai para a lixeira.
- Mover ou renomear uma página mantém links, imagens, cards do canvas e marcos, e não mexe nos `[[...]]` de exemplos de código.
- `[[Page|label]]` e `[[Page#section]]` funcionam.
- Você pode colar ou soltar uma imagem numa página, e as imagens aparecem em páginas pessoais.
- Um card danificado não bloqueia mais o quadro inteiro, e um card com status desconhecido continua visível.
- A janela de uma tarefa salva só os campos que você mudou, e `Escape` pergunta antes de jogar seu texto fora.
- Um duplo clique em `Iniciar chat` não inicia mais dois agentes.
- O Kanban abre o quadro que você já tem em vez de às vezes oferecer um novo.
- Os atalhos do Atlas funcionam nos layouts de teclado russo e ucraniano.
- Um link wiki escrito com maiúsculas e minúsculas diferentes agora também funciona para anexar uma página a um pedido e para renomear.
- Mover uma de duas páginas com o mesmo título não redireciona mais os links que apontam para a outra.
- As páginas do Atlas agora mostram imagens `data:`, e imagens da web aparecem como um link `Abrir imagem` em vez de nada.
- Campos que você adicionou à mão no cabeçalho de um card não se perdem mais quando o card é salvo.
- No Mac, a tecla de apagar de sempre remove um card do canvas.
- Redimensionar a janela não reseta mais a sua visão do canvas.
- Cores personalizadas `#rrggbb` de um canvas importado aparecem.
- O `Enter` que confirma a digitação de caracteres chineses ou japoneses não fecha mais antes da hora o campo de rótulo do canvas nem o diálogo de mover.
- Se o projeto for trocado por outro lugar, como o seu celular, o texto não salvo da página agora é mantido em vez de jogado fora.
- Um arquivo que não é UTF-8 não é mais danificado ao ser salvo no Atlas: ele não é aberto para edição.
- Páginas salvas com BOM agora têm o título e o autor lidos corretamente.
- Salvar as colunas do quadro não sobrescreve mais uma mudança mais recente no quadro.
- A prévia de uma página num canvas agora se atualiza depois que outro programa edita a página.
- Páginas do projeto podem ser apagadas quando a pasta com os dados do Flecten está em outro disco.

#### Navegador do agente

- Um clique num campo de arquivo abre o diálogo de arquivos normal do seu computador, para arquivos de até 50 MB.
- Um download não substitui mais um arquivo com o mesmo nome, e a janela mostra onde ele foi salvo.
- Seu próprio site em `localhost` com um certificado autoassinado abre no modo `devtools`.
- `Ctrl+C` e `Ctrl+X` no navegador copiam para a sua área de transferência, e textos muito longos são colados por inteiro.
- A espera por um texto olha todas as ocorrências e dentro de frames incorporados.
- Conexões WebSocket e o corpo completo de requisições longas estão no log de rede.
- Uma página com um script sem fim para o agente por no máximo cinco minutos, não por mais de meia hora.
- Um login feito com o cofre bloqueado é salvo quando você o desbloqueia.
- `type` com um `ref` agora digita naquele elemento, e falha sem digitar se ele não puder receber o teclado, em vez de digitar onde o foco estivesse.
- Fechar uma aba em segundo plano não muda mais você e o agente para outra página.
- Uma aba que travou é fechada e o agente recebe o endereço dela, em vez de continuar ativa e responder a todo comando com erro.
- `browser_read` lê todos os frames incorporados de uma página, não só os dez primeiros documentos.
- Um diálogo que abre enquanto a página carrega é informado na hora, em vez de depois de 30 segundos como uma página que não abriu.

#### Busca na web

- Um captcha ou uma página de erro não são mais tratados como "nada encontrado": o próximo serviço é consultado e você vê por que o primeiro falhou.
- A busca limitada a um site funciona com o DuckDuckGo e os outros serviços que não têm esse filtro.
- As páginas são lidas direito: células mescladas, listas aninhadas, citações, código em tabelas e legendas de imagens são mantidos, e o texto oculto fica de fora.
- Sites que definem cookies durante um redirecionamento abrem, e arquivos compactados não chegam mais ao modelo como lixo.
- Um serviço de busca que falhou é consultado por último durante cinco minutos.
- A configuração de conteúdo da página na busca na web agora passa ao modelo o texto das páginas vindo de `Tavily`, `Brave`, `Firecrawl` e `Jina`.
- Quando um serviço de busca não consegue filtrar por data, a resposta agora diz que os resultados podem ser de qualquer data.
- Links em páginas baixadas que definem `<base href>` agora levam ao endereço certo.
- Códigos como `&mdash;` e `&copy;` em páginas baixadas agora viram os caracteres que representam.
- Um `>` dentro de um atributo HTML não vaza mais marcação para o texto da página nem faz perder um link.
- Uma verificação anti-bot do `Cloudflare` ou do `AWS WAF` entregue com status 200 agora é um erro, não conteúdo da página.
- Os domínios de busca permitidos e bloqueados agora funcionam quando escritos como endereços completos ou em letras não latinas, como o cirílico.
- Anúncios não aparecem mais entre os resultados do `DuckDuckGo`.
- Uma página com uma tag `nav`, `aside` ou `svg` não fechada não perde mais tudo o que vem depois.
- Uma busca que recebe `429` ou uma falha temporária agora pode ser repetida, o `web_fetch` tenta de novo no `429`, e esperas curtas de `Retry-After` são respeitadas.
- Definir só o idioma da busca ou só a região agora funciona com o `DuckDuckGo` e o `Bing`.
- Feeds que informam a codificação na declaração `XML`, e páginas que a declaram tarde, agora são lidos nessa codificação.
- Uma página que redireciona com `meta refresh` mostra ao agente o endereço de destino em vez de um texto vazio.
- Títulos e descrições dos resultados do `Brave` não chegam mais com tags HTML e códigos de entidade.
- Descrições de busca com várias linhas agora são citadas abaixo do resultado em vez de parecerem resultados extras.
- A resposta de um serviço de busca agora é limitada a 8 MB; uma maior é um erro.
- Links `data:` enormes não são mais copiados para o texto das páginas baixadas.

#### Revisão de código

- A alteração em revisão não consegue mais dar instruções ao revisor nem esconder o próprio código via `.gitattributes`.
- Um arquivo pulado ou cortado deixa a revisão incompleta, e só contam como lidos os arquivos que o revisor realmente abriu.
- Um revisor que fica sem orçamento entrega o que encontrou, e um que travou é iniciado mais uma vez.
- O mesmo defeito encontrado por vários modelos aparece uma vez só.
- Um apontamento que você marcou como `Intencional` não volta com outras palavras, e você pode tirar a marca.
- Linhas e arquivos apagados também são revisados.
- As sugestões podem ser interrompidas enquanto estão sendo geradas.
- Um verificador agora só pode descartar um apontamento citando uma linha; uma explicação sozinha o deixa sem solução.
- A revisão de um commit ou intervalo agora tira a lista de arquivos, as regras e a conferência das citações daquela revisão, não da sua pasta de trabalho.
- Arquivos rastreados pelo Git agora são revisados mesmo em pastas com nome de saída de build, como `out`, `target` ou `vendor`.
- Quando um projeto é grande demais para ser listado inteiro, a revisão agora diz que a lista foi cortada.
- No modo enxame, a revisão de um intervalo ou de um escopo descrito agora mostra o número de agentes como um mínimo, "ou mais".
- O agente agora vê quais arquivos uma revisão não leu ou pulou, então não pode tomá-los como verificados.
- O aviso sobre uma terceira rodada de revisão agora conta só as execuções concluídas do mesmo alvo e da mesma base.
- Um `REVIEW.md` que é um link simbólico agora aplica as regras dele em vez do caminho do link.
- Um link simbólico novo e não rastreado não envia mais ao modelo de revisão o arquivo por trás dele, talvez fora do projeto.
- Os apontamentos já coletados agora são mantidos quando o app ou o computador para no meio de uma revisão.
- Editar arquivos enquanto uma revisão roda não reduz mais a confiança dos apontamentos dela.
- Um apontamento que cita uma linha apagada não é mais rebaixado para confiança baixa.
- Um submódulo movido agora aparece como pulado por ser um submódulo, não como arquivo ausente.
- Num clone raso, revisar um commit sem pai agora é recusado com uma explicação em vez de revisar o projeto inteiro.
- Se o chat que ia corrigir os apontamentos não consegue iniciar, eles não ficam mais marcados como em correção.
- Um agente de revisão agora para depois de 60 minutos e entrega o que encontrou.
- Se o salvamento final de uma revisão falhar, por exemplo com o disco cheio, a execução agora mostra o erro e continua disponível.
- Depois de trocar de projeto, a aba de revisão não mostra mais as execuções e sugestões do projeto anterior.
- Quando uma subpasta de um repositório está aberta, a revisão agora diz quantas mudanças fora dela ficaram de fora.
- Quando o Git falha ou estoura o tempo ao contar as mudanças, a revisão agora informa a falha em vez de "nenhuma mudança".
- O primeiro commit de um repositório `SHA-256` agora pode ser revisado.

#### MCP, skills e módulos

- Servidores que precisam de mais de 25 segundos para iniciar conectam, e `timeoutMs` define quanto esperar.
- Um servidor que vive caindo é reiniciado uma vez por minuto depois de cinco tentativas rápidas, não sem fim, e um servidor volta depois que a rede caiu.
- O `npx` do `nvm` ou do Homebrew é encontrado quando o Flecten é aberto pelo menu ou pelo Dock.
- O login pelo Microsoft Entra funciona sem pedir consentimento do administrador.
- O login num servidor de um projeto em outro computador termina sozinho.
- Caracteres invisíveis nas descrições de ferramentas não chegam mais ao modelo.
- Skills escritas para o Claude funcionam quando limitam ferramentas, usam campos opcionais à vontade ou ficam em subpastas.
- Um `/skill` enviado enquanto o agente trabalha roda como skill, e o modelo não inicia skills feitas só para você.
- Os módulos são atualizados no lugar, e a versão anterior com as suas edições fica em `.flecten/modules-removed`.
- Um módulo que trava ao iniciar não mantém mais o projeto fechado.
- Um widget MCP cujo resultado passa de 1 MB agora diz que recebeu só o texto, em vez de não mostrar nada sem explicação.
- Dois projetos que renovam ao mesmo tempo o mesmo login MCP não obrigam mais você a fazer login de novo.
- O login MCP não falha mais por causa de uma barra no fim do endereço do emissor ou do modelo `{tenantid}` do Microsoft Entra.
- O login MCP pelo Microsoft Entra agora volta para `http://localhost`, que o portal dele aceita; se você registrou `127.0.0.1`, adicione `localhost`.
- Ferramentas MCP cujo schema de entrada não tem `type`, como um schema vazio, não são mais descartadas.
- O login MCP funciona com um ID ou segredo de cliente que contenha caracteres especiais.
- Em execuções sem janela, uma pergunta de um servidor MCP é recusada na hora em vez de esperar dez minutos.
- Hooks com condições `path` ou `pathPrefix` agora veem os arquivos alterados pelo `apply_patch`, então os hooks de proteção não podem mais ser contornados assim.
- Os hooks `stop` rodam só quando o agente termina, não quando uma execução é cortada por um limite ou um erro.
- Cópias temporárias de módulos não se acumulam mais em `.flecten/module-runtime`.
- Acabaram os falsos avisos de "overrides" quando pastas vinculadas levam à mesma skill.
- Um download lento do catálogo de módulos não bloqueia mais outras mudanças de módulos.
- Uma instalação de módulo interrompida não deixa mais uma pasta escrita pela metade que impede instalar de novo.
- Uma segunda parada, forçada, agora interrompe os hooks `stop` e `sessionEnd`.
- Numa paleta clara, os widgets `MCP` e os cards de resumo não são mais informados de que o tema é escuro.

#### Memória e Twin

- Um fato esquecido ou expirado pode ser salvo de novo, e um esquecido não continua vivo no histórico compactado.
- Desligar o Twin o para na hora.
- O Twin aprende só com as suas próprias palavras, não com texto colado, outros agentes ou notas de serviço.
- Um comentário pontual não vira mais uma regra permanente, e o histórico antigo não anula mais um hábito mais novo.
- O aprendizado diz o que não conseguiu ler em vez de informar "concluído".
- Uma memória com um prazo de validade que já passou agora é rejeitada em vez de ser dada como salva.
- Texto escrito por um modelo, como a resposta de um subagente, não conta mais como evidência observada para a memória.
- Um resumo de conversa em que o modelo responde com uma lista não cai mais no resumo mecânico.
- Uma única lição inválida do modelo não descarta mais o lote inteiro do Twin, de até 120 mensagens.
- Depois que o orçamento é gasto, o Twin não chama mais o modelo para aprender uma lição.
- O Twin não pula mais em silêncio mensagens que têm algo a mascarar, como depois da palavra `password`: ele aprende com o texto mascarado.
- O Twin não registra mais edições que falharam como feitas quando aprende.
- O treinamento do Twin agora escaneia as fontes selecionadas de novo em vez de usar a lista de arquivos de um escaneamento anterior.
- Comentários que você faz enquanto o Twin está treinando agora são aprendidos na hora.
- Esquecer um exemplo do Twin agora também retira o padrão que não tem mais duas sessões por trás.
- O Twin agora aprende com mensagens muito longas, mantendo o começo e o fim, em vez de pulá-las.
- O Twin encontra históricos movidos por `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `PI_CODING_AGENT_DIR`, `XDG_DATA_HOME` ou `HERMES_HOME`.
- O Twin agora é instruído a julgar só as edições do chat que ele acompanha, não as mudanças que você ou outros chats fizeram.
- Quando nem todas as regras gerais do Twin cabem, as mais novas vão primeiro e ele é avisado de quantas ficaram de fora.
- Mensagens cujas lições do Twin não couberam na fila de 100 não são mais marcadas como aprendidas.
- Um mesmo comentário não é mais aprendido e pago duas vezes, uma ao vivo e outra durante a importação.
- Passadas as 240 entradas, o Twin continua vendo as conclusões anteriores, então não reformula mais a mesma.

#### Lines

- Eventos, prazos, lembretes e tarefas sobrevivem a uma reinicialização, e uma linha fica sabendo quando a tarefa dela foi cortada ou não conseguiu começar.
- Uma pergunta feita em segundo plano não segura mais tudo o que vem depois.
- Quando o acesso ao GitHub é perdido, as configurações mostram o motivo.
- Uma revisão no GitHub é anexada ao commit que a linha realmente leu.
- Uma linha com arquivos danificados não para mais as outras.
- As notificações de aprovação chegam no seu idioma.
- Uma linha não recebe mais `Done.` quando o modelo do Flamewake não respondeu nada e não fez nada: a tarefa é informada como falha.
- Quando uma tarefa que uma linha passou ao Flamewake falha no modelo, a linha recebe o motivo em vez de `The request failed.`
- Um lembrete ou uma verificação agendada de uma linha cujo turno falha ou é interrompido por uma reinicialização agora roda de novo, em até três novas tentativas.
- Uma resposta para um canal de plugin não se perde mais em silêncio enquanto o processo do plugin reinicia.
- O resumo, a verificação noturna e os eventos de monitoramento de uma linha agora só são marcados como feitos depois que terminam.
- Uma mensagem que chega a uma linha bem quando o turno dela acaba não ganha mais um turno em que o `say` falha.
- Remover uma linha agora cita as tarefas que não foi possível parar.
- Um monitoramento diário perdido porque o computador ficou desligado o dia todo agora roda uma vez quando ele volta, dentro de uma semana.
- Um card de "aguardando você" não fica mais depois que o processo do projeto que perguntou morreu.
- Todas as instalações do seu GitHub App são listadas quando há mais de cem.
- Mencionar uma linha no GitHub agora a acorda, não importa se você usa maiúsculas ou minúsculas.
- Se a primeira saudação de uma linha nova falhar, ela é tentada de novo.
- Mover o Lines para um servidor não falha mais quando o histórico tem imagens ou outros arquivos binários. Atualize o servidor também.

#### Celular, servidor e outros computadores

- Conectar a um computador por SSH voltou a funcionar no Windows: o Flecten dizia "ssh is not installed" mesmo estando instalado. ([#32](https://github.com/AnnenkovLabs/flecten/issues/32))
- Uma mensagem enviada do celular durante uma reconexão é entregue.
- Mudar uma configuração de acesso remoto sem relação não muda mais o endereço do celular.
- `Enter` numa tela de toque começa uma nova linha em vez de enviar a mensagem.
- Arquivos grandes e arquivos com nomes longos em alfabetos não latinos são enviados do celular.
- As notificações somem quando você abre o chat, e dispositivos que você abandonou há muito tempo não as recebem mais.
- As conexões funcionam atrás de um proxy HTTP e com um certificado raiz privado.
- Um túnel nomeado só aparece como ligado quando está conectado, e o Tailscale é tentado de novo se não estava pronto.
- Quando o celular perde a rede com um chat aberto, as notificações agora se perdem por no máximo 40 segundos em vez de dois minutos.
- Uma notificação no celular que falha por erro de rede ou do servidor é enviada mais uma vez depois de cinco segundos.
- Tocar numa notificação agora abre o chat mesmo antes de a página ter sido recarregada pela primeira vez.
- No macOS e no Windows, um túnel do `cloudflared` que ficou rodando depois de uma queda agora é encerrado na próxima inicialização do serviço em segundo plano.
- Numa rede local em `HTTP` puro, copiar texto e mostrar widgets `MCP` agora funcionam.
- Via `SSH`, um serviço de agentes que estava ocupado demais para reiniciar depois de uma atualização agora recebe o pedido de novo a cada conexão até reiniciar.

#### Ditado

- A gravação é mantida quando o reconhecimento falha, e você pode tentar de novo.
- O ditado continua quando o chat começa a trabalhar, e o texto volta para o rascunho certo se você trocar de chat.
- Provedores que não aceitam WebM funcionam.
- Se a placa de vídeo travar, o reconhecimento passa para o processador depois de 90 segundos.
- As primeiras palavras depois do clique não se perdem mais, e um microfone mudo é apontado como o motivo.
- Uma gravação quase muda não é mais enviada para reconhecimento, então não tem como virar uma frase inventada.
- O ditado não coloca mais um espaço entre frases em japonês ou chinês.

#### Flamewake

- Depois de uma ação recusada, o resto daquela resposta não é executado, e as teclas pressionadas são soltas.
- Nenhum print da tela é tirado quando as janelas privadas não podem ser reconhecidas.
- Uma chave nova errada não substitui mais a que funciona.
- O texto ditado que não pôde ser inserido é mostrado junto ao cursor.
- O microfone fecha quando a tela é bloqueada, e um microfone perdido é percebido no Windows.
- No Windows, atalhos e caracteres que precisam de `Shift` são digitados corretamente.
- No macOS, uma linha com quebra de linha do Windows não envia mais uma mensagem duas vezes.
- Girar ou trocar um monitor no Hyprland não desloca mais os cliques.
- Um log de conversa cortado no meio de um caractere não impede mais o Flamewake de iniciar.
- Um arquivo de notas ilegível não derruba mais o Flamewake: ele é pulado e as outras notas continuam carregando.
- Uma mensagem que o Flecten não aceitou volta para o campo do Flamewake, e uma com mais de 8000 caracteres não é enviada e mostra o limite.
- Uma fala longa sem pausas agora é dividida depois de um minuto no Flamewake, em vez de crescer na memória sem limite.
- Uma verificação atrasada de uma chave ou modelo já substituído não muda mais o status do que você usa agora.
- Quando salvar uma configuração como o microfone falha, a página do Flamewake mostra o valor realmente em uso.
- Um arquivo de configurações que não pode ser lido é citado junto com o motivo, e o Flamewake não tira prints da tela até ele ficar legível, em vez de usar os padrões.
- Uma requisição ao modelo que falha no Flamewake é enviada mais uma vez em vez de encerrar a tarefa, a não ser que já tenha começado uma ação ou que a chave tenha sido recusada.
- Uma pausa entre passos de entrada é limitada a 60 segundos, então o modelo não consegue mais deixar uma tarefa parada por dias.
- Uma fala reconhecida tarde, depois que você apertou Parar, não inicia mais uma tarefa, mesmo que você já tenha voltado a falar.
- Quando o reconhecimento de fala não dá conta, o Flamewake fecha o microfone depois de um minuto de atraso e avisa, em vez de enfileirar áudio sem limite.
- No Hyprland, um desktop que para de responder não congela mais o Flamewake e o botão Parar dele: a requisição é abandonada depois de 2 segundos.
- Um movimento do ponteiro para fora das coordenadas da tela é recusado, em vez de ser levado até a borda e clicado ali.
- No Windows, janelas da barra de tarefas sem título podem ser vistas e escolhidas; elas aparecem como `untitled`.
- No macOS, o Flamewake se recusa a digitar quando outra janela do mesmo app está com o teclado, se o app informar qual é essa janela.
- No Windows, a sua janela recupera o foco mesmo quando a entrada do Flamewake abriu um diálogo no programa com que ele estava trabalhando.
- Um clique por coordenadas do print é recusado quando a janela desde então foi movida, fechada ou coberta.
- No macOS, um print da tela que o sistema nunca entrega é abandonado depois de 5 segundos em vez de deixar o Flamewake esperando.
- No Windows, uma quebra de linha dividida entre duas partes da resposta em streaming não aperta mais `Enter` duas vezes.
- O download dos modelos de fala pode ser cancelado, um download travado é abandonado depois de um minuto, e um segundo clique não inicia mais outro.
- Digitar enquanto o texto ditado está sendo inserido não duplica mais o começo dele no macOS nem corta o resto no Linux.

#### VR

- O card de aprovação mostra o comando inteiro, e o card do plano mostra o plano, não só o título.
- Um comando reportado como falho não é mais executado depois.
- Tirar o headset ou abrir o menu do sistema pausa a rodada.
- O computador não fala mais com uma sala vazia depois que você sai do VR.
- O headset continua tentando conectar se o computador não respondeu.
- Corrigir uma palavra não envia mais o pedido inteiro uma segunda vez.
- O texto que não pôde ser enviado volta para o teclado.
- Uma cena que um modelo lento leva mais de 30 segundos para escrever agora aparece, e desistir dela cancela a requisição no computador.
- Quando o computador não recebe a sua resposta a um card, o card volta e você pode responder de novo.
- Um detector de fala que não consegue iniciar não impede mais o headset de se conectar ao computador.
- Uma frase reconhecida depois que você trocou de chat não é mais enviada ao chat novo: ela vai para o teclado.
- O sino não mostra mais o trabalho como parado quando a parada falhou, e avisa disso.
- O contador de agachamentos não congela mais depois de um salto repentino na altura da cabeça.
- Sem nenhum projeto aberto no computador, o headset pede que você abra um em vez de ficar conectando para sempre.
- Se a detecção de fala não carregar, o headset para de ouvir e avisa uma vez em vez de repetir o erro.
- Não conseguir abrir outro projeto pelo menu não fecha mais a conexão que você já tinha.

#### Instalação e atualizações

- Um registro danificado da migração de chats não mantém mais um projeto fechado: `Reparar e continuar` o deixa de lado e os chats ficam no lugar. ([#25](https://github.com/AnnenkovLabs/flecten/issues/25))
- Uma atualização pergunta antes de interromper chats, comandos, terminais ou arquivos não salvos.
- No Linux, o arquivo agora se chama sempre `Flecten-linux-x86_64.AppImage`, então os atalhos sobrevivem às atualizações: crie o seu mais uma vez depois desta.
- O AppImage inicia sem `libfuse2`, e as próximas atualizações baixam só o que mudou.
- Uma atualização não apaga mais o AppImage quando o disco está cheio.
- Depois de uma atualização, o serviço em segundo plano volta a iniciar no Windows e é substituído no macOS.
- Abrir um link para um chat de outro projeto não faz mais o app travar na inicialização, e os links `flecten://` funcionam com um AppImage.
- O proxy do sistema no Windows e no macOS é usado sozinho.
- Uma atualização do servidor espera até uma hora pelos agentes em trabalho, e uma interrompida é revertida.
- No Linux, depois que você apaga o AppImage, o serviço em segundo plano remove a própria inicialização automática e encerra em vez de continuar rodando.
- No macOS, quando uma atualização falha porque o Flecten está rodando de uma imagem de disco, a mensagem agora diz para você arrastá-lo para Aplicativos.
- Um serviço em segundo plano ocioso de uma versão incompatível agora é reiniciado pelo próprio app, em vez de dar um erro citando um comando que talvez você não tenha.

</details>

[Todas as mudanças desde a 0.3.0](https://github.com/AnnenkovLabs/flecten/compare/v0.3.0...v0.3.1)

Leia em: [English](https://github.com/AnnenkovLabs/flecten/blob/main/CHANGELOG.md) · [Русский](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/ru.md) · [Українська](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/uk.md) · [Español](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/es.md) · [日本語](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/ja.md) · [简体中文](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/zh-Hans.md)
