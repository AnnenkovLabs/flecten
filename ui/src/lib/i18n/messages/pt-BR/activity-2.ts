// Plain interface copy. Keep runtime values as numeric parts.
export default {
  "This project is already open in another Flecten window. Close it and send the message again, or open a different project.":
    "O projeto já está aberto em outra janela do Flecten. Feche essa janela e envie a mensagem novamente ou abra outro projeto.",
  "The core returned an invalid response.": "Resposta inválida do processo do agente.",
  "The provider is not configured. Open Settings and check the key.":
    "O provedor não está configurado. Abra as configurações e verifique a chave.",
  "Connection to the core was lost. Start the task again.":
    "A conexão com o processo do agente caiu. Clique em Continuar.",
  "The core is only available in the app.": "Requer o aplicativo desktop do Flecten.",
  "The provider reached its limit.": "O provedor atingiu o limite.",
  "The provider rate-limited requests.": "O provedor limitou a frequência das solicitações.",
  "The subscription's 5-hour limit has been reached.":
    "O limite de 5 horas da assinatura foi atingido.",
  "The subscription's weekly limit has been reached.":
    "O limite semanal da assinatura foi atingido.",
  "Your provider account has run out of funds. Add funds or use a different key.":
    "O saldo da conta no provedor acabou. Adicione saldo ou troque a chave.",
  "at {0}": ["às ", 0],
  "{0} at {1}": [0, " às ", 1],
  "{0} Resets {1}.": [0, " O limite será redefinido ", 1, "."],
  "The run stopped with an error. See the reason below.":
    "A execução foi interrompida por um erro. Veja o motivo abaixo.",
  "Rate limit": "Limite de solicitações",
  "5-hour limit": "Limite de 5 horas",
  "Weekly limit": "Limite semanal",
  "No connection to provider": "Sem conexão com o provedor",
  "Provider overloaded": "Provedor sobrecarregado",
  "Compacting context and retrying": "Compactando o contexto e tentando novamente",
  "Retrying request": "Repetindo a solicitação",
  "the primary model hit its rate limit": "o modelo principal atingiu o limite de solicitações",
  "the primary model ran out of quota": "a cota do modelo principal acabou",
  "the primary model's provider is overloaded":
    "o provedor do modelo principal está sobrecarregado",
  "no connection to the primary model": "sem conexão com o modelo principal",
  "the primary model did not respond in time": "o modelo principal não respondeu a tempo",
  "the proxy blocked the request to the primary model":
    "o proxy bloqueou a solicitação ao modelo principal",
  "the primary model failed recently, so the request went straight to the next model":
    "o modelo principal falhou recentemente, e a solicitação foi encaminhada diretamente ao próximo modelo",
  "the primary model did not respond": "o modelo principal não respondeu",
  "sending again": "enviando novamente",
  "retrying in {0} s": ["nova tentativa em ", 0, " s"],
  "resuming automatically in {0} min, {1}": ["retomarei automaticamente em ", 0, " min, ", 1],
  "resuming automatically {0}": ["retomarei automaticamente ", 0],
  "The task is still running. Stop it first": "A tarefa ainda está em execução: pare-a primeiro",
  "Task moved to trash": "Tarefa movida para a lixeira",
  "The server did not return a new task": "Não foi possível criar uma nova tarefa",
  "Task copied": "Tarefa copiada",
  project: "projeto",
  you: "você",
  "Could not open task: {0}": ["Não foi possível abrir a tarefa: ", 0],
  "Message was not queued: {0}": ["A mensagem não foi adicionada à fila: ", 0],
  "The core is only available in the app. Open the Electron window.":
    "Requer o aplicativo desktop do Flecten.",
  "Could not stop: {0}": ["Não foi possível parar: ", 0],
  task: "tarefa",
  "Could not open the task. Select it again. {0}": [
    "Não foi possível abrir a tarefa. Selecione-a novamente. ",
    0,
  ],
  "“{0}” is waiting for permission: {1}": ["“", 0, "” aguarda permissão: ", 1],
  "“{0}”: background command finished": ["“", 0, "”: o comando em segundo plano terminou"],
  "The core cannot start. Check Settings and restart the app.":
    "O processo do agente não pôde iniciar. Verifique as Configurações e reinicie o Flecten.",
  "The core stopped during the run. Restarting":
    "O processo do agente parou durante a execução. Reiniciando…",
  "Restarting core": "Reiniciando agente…",
  ", waiting for you: {0}": [", aguardando você: ", 0],
  "Resuming interrupted tasks: {0}{1}": ["Retomando tarefas interrompidas: ", 0, 1],
  "Interrupted tasks: {0}. Open a task and click Continue": [
    "Tarefas interrompidas: ",
    0,
    ". Abra a tarefa e clique em “Continuar”",
  ],
  "Collapse calls": "Recolher chamadas",
  "Show each call": "Mostrar cada chamada",
  "Hide details": "Ocultar detalhes",
  "Show details": "Mostrar detalhes",
  "Cancel call: the process will stop and the model will be notified of the cancellation":
    "Parar esta chamada e encerrar seus processos filhos",
  "Cancel: {0}": ["Cancelar: ", 0],
  action: "ação",
  actions: "ações",
  thinking: "pensando",
  thought: "pensou",
  "Hide actions": "Ocultar ações",
  "Show actions": "Mostrar ações",
  Worked: "Trabalhou",
  "Background commands and run budget": "Comandos em segundo plano e orçamento da execução",
  "Stop background command {0}": ["Interromper comando em segundo plano ", 0],
  "Limit reached": "Limite atingido",
  "Near limit": "Perto do limite",
  "Scroll down, new messages: {0}": ["Ir para baixo, novas mensagens: ", 0],
  "Scroll to latest message": "Ir para a última mensagem",
  "Task progress": "Andamento da tarefa",
  "Scroll down": "Ir para baixo",
  "Search conversation": "Buscar na conversa",
  "Previous match": "Resultado anterior",
  "Next match": "Próximo resultado",
  "Close search": "Fechar busca",
  times: "vez",
  " {0} s": [" ", 0, " s"],
  "Out of credits": "Sem créditos",
  "Authentication failed": "Falha na autenticação",
  "Your API key was rejected or is missing. Check the key in Providers.":
    "Sua chave de API foi rejeitada ou está ausente. Verifique a chave em Provedores.",
  "Access denied": "Acesso negado",
  "This key does not have permission for the selected model or endpoint.":
    "Esta chave não tem permissão para o modelo ou endpoint selecionado.",
  "Model not found": "Modelo não encontrado",
  "The provider could not find this model or endpoint. Choose another model in Providers.":
    "O provedor não encontrou este modelo ou endpoint. Escolha outro modelo em Provedores.",
  "Blocked by safety policy": "Bloqueado pela política de segurança",
  "The provider's safety filter blocked this request. Rephrase your prompt and try again.":
    "O filtro de segurança do provedor bloqueou esta solicitação. Reformule sua mensagem e tente novamente.",
  "Context window is full": "Janela de contexto cheia",
  "The conversation still exceeds the model limit after split compaction. Compact history or start a new task.":
    "A conversa ainda excede o limite do modelo após a compactação em etapas. Compacte o histórico ou inicie uma nova tarefa.",
  "Invalid request": "Solicitação inválida",
  "The provider rejected the request parameters. Check your model settings or attachments.":
    "O provedor rejeitou os parâmetros da solicitação. Verifique as configurações do modelo ou os anexos.",
  "Usage limit reached": "Limite de uso atingido",
  "Open Providers": "Abrir Provedores",
  "Compact context": "Compactar contexto",
} as const;
