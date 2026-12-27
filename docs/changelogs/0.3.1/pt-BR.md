# Flecten 0.3.1

27 de dezembro de 2026 · Beta

Esta versão é basicamente de consertos. Corrigimos o que você reportou aqui e no Telegram, depois lemos os issue trackers de mais de cem projetos parecidos e conferimos cada reclamação no Flecten. 525 delas também valiam para nós, e 512 foram corrigidas.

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
<summary>Mais correções (175)</summary>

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

#### Segurança

- Senhas dentro de endereços de banco de dados e mais tipos de chaves são mascaradas, e o texto comum depois de `token` ou `password` não é mais cortado.
- Arquivos `.env` e chaves que o Git não rastreia não são mais enviados ao modelo de revisão.
- O `web_fetch` recusa mais tipos de endereços que levam à sua rede local.
- Os três alertas abertos do CodeQL no nosso próprio código foram corrigidos: como as chaves aleatórias são criadas, como as interfaces de rede são listadas e como os nomes de logos são decodificados.

#### Sandbox e comandos

- `npm install`, `cargo build` com uma dependência nova e outros gerenciadores de pacotes funcionam no sandbox: os caches deles eram somente leitura.
- O `nvidia-smi` e programas que calculam na placa de vídeo a enxergam.
- Builds grandes não são mais mortos por um limite de 64 processos: agora são 512.
- O `pkill` de um agente não consegue mais fechar seus programas nem o próprio Flecten, e o `pkill -f` não mata mais o próprio shell.
- O que o seu perfil de login imprime não vai mais parar no resultado de todo comando.
- A saída completa de uma tarefa em segundo plano é mantida, não só o último megabyte.
- Os comandos encontram o `bash` em sistemas sem `/bin/bash`, e no macOS enxergam as ferramentas instaladas na pasta pessoal.

#### Terminal

- `Ctrl+V` e `Ctrl+F` vão para programas em tela cheia como o `vim`; colar e buscar continuam em `Ctrl+Shift+V` e `Ctrl+Shift+F`.
- Emojis não deslocam mais a linha do cursor.
- Links criados por programas abrem, e um link quebrado em duas linhas abre inteiro.
- A busca encontra texto dividido por uma quebra de linha.
- `vim`, `tmux` e programas via SSH podem copiar para a sua área de transferência.
- `Option` digita caracteres especiais no macOS.
- Editar uma mensagem não fecha mais os terminais do chat.

#### Desfazer e histórico

- O desfazer traz de volta arquivos grandes, arquivos escondidos pelo `.gitignore` e arquivos em repositórios aninhados.
- Desfazer um comando não mexe no que outros mudaram nesse meio-tempo.
- `/undo` funciona depois de subagentes, volta mais quando repetido, e `/redo` lembra onde estava depois de recarregar.
- O desfazer também restaura as permissões de arquivo e remove as pastas vazias que um comando criou.
- Um link ou uma pasta no caminho não interrompe mais um desfazer pela metade.
- Não dá para reverter arquivos debaixo de um agente trabalhando, e o agente fica sabendo quais arquivos foram revertidos.
- O que não pode ser desfeito é nomeado em vez de passar em silêncio.
- Os snapshots de um projeto ocupam até 2 GiB, não o quanto quiserem.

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

#### Navegador do agente

- Um clique num campo de arquivo abre o diálogo de arquivos normal do seu computador, para arquivos de até 50 MB.
- Um download não substitui mais um arquivo com o mesmo nome, e a janela mostra onde ele foi salvo.
- Seu próprio site em `localhost` com um certificado autoassinado abre no modo `devtools`.
- `Ctrl+C` e `Ctrl+X` no navegador copiam para a sua área de transferência, e textos muito longos são colados por inteiro.
- A espera por um texto olha todas as ocorrências e dentro de frames incorporados.
- Conexões WebSocket e o corpo completo de requisições longas estão no log de rede.
- Uma página com um script sem fim para o agente por no máximo cinco minutos, não por mais de meia hora.
- Um login feito com o cofre bloqueado é salvo quando você o desbloqueia.

#### Busca na web

- Um captcha ou uma página de erro não são mais tratados como "nada encontrado": o próximo serviço é consultado e você vê por que o primeiro falhou.
- A busca limitada a um site funciona com o DuckDuckGo e os outros serviços que não têm esse filtro.
- As páginas são lidas direito: células mescladas, listas aninhadas, citações, código em tabelas e legendas de imagens são mantidos, e o texto oculto fica de fora.
- Sites que definem cookies durante um redirecionamento abrem, e arquivos compactados não chegam mais ao modelo como lixo.
- Um serviço de busca que falhou é consultado por último durante cinco minutos.

#### Revisão de código

- A alteração em revisão não consegue mais dar instruções ao revisor nem esconder o próprio código via `.gitattributes`.
- Um arquivo pulado ou cortado deixa a revisão incompleta, e só contam como lidos os arquivos que o revisor realmente abriu.
- Um revisor que fica sem orçamento entrega o que encontrou, e um que travou é iniciado mais uma vez.
- O mesmo defeito encontrado por vários modelos aparece uma vez só.
- Um apontamento que você marcou como `Intencional` não volta com outras palavras, e você pode tirar a marca.
- Linhas e arquivos apagados também são revisados.
- As sugestões podem ser interrompidas enquanto estão sendo geradas.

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

#### Memória e Twin

- Um fato esquecido ou expirado pode ser salvo de novo, e um esquecido não continua vivo no histórico compactado.
- Desligar o Twin o para na hora.
- O Twin aprende só com as suas próprias palavras, não com texto colado, outros agentes ou notas de serviço.
- Um comentário pontual não vira mais uma regra permanente, e o histórico antigo não anula mais um hábito mais novo.
- O aprendizado diz o que não conseguiu ler em vez de informar "concluído".

#### Lines

- Eventos, prazos, lembretes e tarefas sobrevivem a uma reinicialização, e uma linha fica sabendo quando a tarefa dela foi cortada ou não conseguiu começar.
- Uma pergunta feita em segundo plano não segura mais tudo o que vem depois.
- Quando o acesso ao GitHub é perdido, as configurações mostram o motivo.
- Uma revisão no GitHub é anexada ao commit que a linha realmente leu.
- Uma linha com arquivos danificados não para mais as outras.
- As notificações de aprovação chegam no seu idioma.

#### Celular, servidor e outros computadores

- Conectar a um computador por SSH voltou a funcionar no Windows: o Flecten dizia "ssh is not installed" mesmo estando instalado. ([#32](https://github.com/AnnenkovLabs/flecten/issues/32))
- Uma mensagem enviada do celular durante uma reconexão é entregue.
- Mudar uma configuração de acesso remoto sem relação não muda mais o endereço do celular.
- `Enter` numa tela de toque começa uma nova linha em vez de enviar a mensagem.
- Arquivos grandes e arquivos com nomes longos em alfabetos não latinos são enviados do celular.
- As notificações somem quando você abre o chat, e dispositivos que você abandonou há muito tempo não as recebem mais.
- As conexões funcionam atrás de um proxy HTTP e com um certificado raiz privado.
- Um túnel nomeado só aparece como ligado quando está conectado, e o Tailscale é tentado de novo se não estava pronto.

#### Ditado

- A gravação é mantida quando o reconhecimento falha, e você pode tentar de novo.
- O ditado continua quando o chat começa a trabalhar, e o texto volta para o rascunho certo se você trocar de chat.
- Provedores que não aceitam WebM funcionam.
- Se a placa de vídeo travar, o reconhecimento passa para o processador depois de 90 segundos.
- As primeiras palavras depois do clique não se perdem mais, e um microfone mudo é apontado como o motivo.

#### Flamewake

- Depois de uma ação recusada, o resto daquela resposta não é executado, e as teclas pressionadas são soltas.
- Nenhum print da tela é tirado quando as janelas privadas não podem ser reconhecidas.
- Uma chave nova errada não substitui mais a que funciona.
- O texto ditado que não pôde ser inserido é mostrado junto ao cursor.
- O microfone fecha quando a tela é bloqueada, e um microfone perdido é percebido no Windows.
- No Windows, atalhos e caracteres que precisam de `Shift` são digitados corretamente.
- No macOS, uma linha com quebra de linha do Windows não envia mais uma mensagem duas vezes.
- Girar ou trocar um monitor no Hyprland não desloca mais os cliques.

#### VR

- O card de aprovação mostra o comando inteiro, e o card do plano mostra o plano, não só o título.
- Um comando reportado como falho não é mais executado depois.
- Tirar o headset ou abrir o menu do sistema pausa a rodada.
- O computador não fala mais com uma sala vazia depois que você sai do VR.
- O headset continua tentando conectar se o computador não respondeu.
- Corrigir uma palavra não envia mais o pedido inteiro uma segunda vez.
- O texto que não pôde ser enviado volta para o teclado.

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

</details>

[Todas as mudanças desde a 0.3.0](https://github.com/AnnenkovLabs/flecten/compare/v0.3.0...v0.3.1)

Leia em: [English](https://github.com/AnnenkovLabs/flecten/blob/main/CHANGELOG.md) · [Русский](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/ru.md) · [Українська](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/uk.md) · [Español](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/es.md) · [日本語](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/ja.md) · [简体中文](https://github.com/AnnenkovLabs/flecten/blob/main/docs/changelogs/0.3.1/zh-Hans.md)
