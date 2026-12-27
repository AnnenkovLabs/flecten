/** Native close confirmation uses the renderer's validated interface locale. */
const copies = {
  en: { title: "Unsaved files", message: "There are unsaved changes in the IDE.", buttons: ["Keep working", "Close without saving"] },
  "zh-Hans": { title: "未保存的文件", message: "编辑器中有未保存的更改。", buttons: ["继续编辑", "不保存并关闭"] },
  "pt-BR": { title: "Arquivos não salvos", message: "Há alterações não salvas no editor.", buttons: ["Continuar editando", "Fechar sem salvar"] },
  es: { title: "Archivos sin guardar", message: "Hay cambios sin guardar en el editor.", buttons: ["Seguir editando", "Cerrar sin guardar"] },
  ja: { title: "未保存のファイル", message: "エディターに未保存の変更があります。", buttons: ["編集を続ける", "保存せずに閉じる"] },
  uk: { title: "Незбережені файли", message: "У редакторі є незбережені зміни.", buttons: ["Продовжити роботу", "Закрити без збереження"] },
  ru: { title: "Несохранённые файлы", message: "В редакторе есть несохранённые изменения.", buttons: ["Продолжить работу", "Закрыть без сохранения"] },
};

const updates = {
  en: { title: "Install update", message: "Installing now interrupts work that is still running.", chats: "Chats at work", tasks: "Background commands and subagents", terminals: "Terminals", other: "Other work is still running.", buttons: ["Install now", "Later"] },
  "zh-Hans": { title: "安装更新", message: "现在安装会中断仍在进行的工作。", chats: "正在工作的对话", tasks: "后台命令和子代理", terminals: "终端", other: "还有其他工作正在进行。", buttons: ["立即安装", "稍后"] },
  "pt-BR": { title: "Instalar atualização", message: "Instalar agora interrompe o trabalho que ainda está em andamento.", chats: "Conversas em andamento", tasks: "Comandos em segundo plano e subagentes", terminals: "Terminais", other: "Há outro trabalho em andamento.", buttons: ["Instalar agora", "Mais tarde"] },
  es: { title: "Instalar actualización", message: "Instalar ahora interrumpe el trabajo que sigue en marcha.", chats: "Chats trabajando", tasks: "Comandos en segundo plano y subagentes", terminals: "Terminales", other: "Hay otro trabajo en marcha.", buttons: ["Instalar ahora", "Más tarde"] },
  ja: { title: "アップデートのインストール", message: "今インストールすると、実行中の作業が中断されます。", chats: "作業中のチャット", tasks: "バックグラウンドのコマンドとサブエージェント", terminals: "ターミナル", other: "ほかの作業が実行中です。", buttons: ["今すぐインストール", "後で"] },
  uk: { title: "Встановлення оновлення", message: "Встановлення зараз перерве роботу, яка ще триває.", chats: "Чати в роботі", tasks: "Фонові команди та субагенти", terminals: "Термінали", other: "Триває інша робота.", buttons: ["Встановити зараз", "Пізніше"] },
  ru: { title: "Установка обновления", message: "Установка сейчас прервёт работу, которая ещё идёт.", chats: "Чаты в работе", tasks: "Фоновые команды и субагенты", terminals: "Терминалы", other: "Идёт другая работа.", buttons: ["Установить сейчас", "Позже"] },
};

const messages = {
  en: {
    updateNotWritable: "The update was not installed: Flecten cannot write to the folder of its app file. Move the file to a folder of your own and try again.",
    updateNoRoom: "The update was not installed: there is not enough free space in the folder of the Flecten app file.",
    updateMoveToApplications: "The update cannot be installed from here. Drag Flecten into Applications and open it from there.",
    hostBusy: "Background work is still running in the old version of Flecten. Open Flecten again when it ends.",
    hostIncompatible: "The background service runs another version of Flecten that this app cannot work with. Update Flecten, or restart your computer and open it again.",
  },
  "zh-Hans": {
    updateNotWritable: "更新未安装：Flecten 无法写入应用文件所在的文件夹。请将该文件移到你自己的文件夹后重试。",
    updateNoRoom: "更新未安装：Flecten 应用文件所在的文件夹可用空间不足。",
    updateMoveToApplications: "无法从当前位置安装更新。请将 Flecten 拖到“应用程序”文件夹，然后从那里打开。",
    hostBusy: "旧版本的 Flecten 中仍有后台工作在运行。请在工作结束后重新打开 Flecten。",
    hostIncompatible: "后台服务运行的是本应用无法配合的另一个 Flecten 版本。请更新 Flecten，或重启电脑后重新打开。",
  },
  "pt-BR": {
    updateNotWritable: "A atualização não foi instalada: o Flecten não consegue gravar na pasta do arquivo do aplicativo. Mova o arquivo para uma pasta sua e tente de novo.",
    updateNoRoom: "A atualização não foi instalada: não há espaço livre suficiente na pasta do arquivo do Flecten.",
    updateMoveToApplications: "Não é possível instalar a atualização daqui. Arraste o Flecten para Aplicativos e abra-o de lá.",
    hostBusy: "Ainda há trabalho em segundo plano na versão antiga do Flecten. Abra o Flecten de novo quando ele terminar.",
    hostIncompatible: "O serviço em segundo plano executa outra versão do Flecten, incompatível com este aplicativo. Atualize o Flecten ou reinicie o computador e abra-o de novo.",
  },
  es: {
    updateNotWritable: "La actualización no se instaló: Flecten no puede escribir en la carpeta del archivo de la aplicación. Mueve el archivo a una carpeta tuya y vuelve a intentarlo.",
    updateNoRoom: "La actualización no se instaló: no hay suficiente espacio libre en la carpeta del archivo de Flecten.",
    updateMoveToApplications: "No se puede instalar la actualización desde aquí. Arrastra Flecten a Aplicaciones y ábrelo desde allí.",
    hostBusy: "Todavía hay trabajo en segundo plano en la versión anterior de Flecten. Vuelve a abrir Flecten cuando termine.",
    hostIncompatible: "El servicio en segundo plano ejecuta otra versión de Flecten que no es compatible con esta aplicación. Actualiza Flecten o reinicia el equipo y vuelve a abrirlo.",
  },
  ja: {
    updateNotWritable: "アップデートはインストールされませんでした。アプリのファイルがあるフォルダーに Flecten が書き込めません。ファイルをご自分のフォルダーに移してから、もう一度お試しください。",
    updateNoRoom: "アップデートはインストールされませんでした。Flecten のアプリのファイルがあるフォルダーの空き容量が足りません。",
    updateMoveToApplications: "この場所からはアップデートをインストールできません。Flecten を「アプリケーション」にドラッグして、そこから開いてください。",
    hostBusy: "古いバージョンの Flecten でバックグラウンドの作業がまだ実行中です。作業が終わってから Flecten をもう一度開いてください。",
    hostIncompatible: "バックグラウンドサービスで、このアプリと互換性のない別のバージョンの Flecten が動いています。Flecten をアップデートするか、コンピューターを再起動してからもう一度開いてください。",
  },
  uk: {
    updateNotWritable: "Оновлення не встановлено: Flecten не може записувати в теку, де лежить файл програми. Перемістіть файл у власну теку та спробуйте знову.",
    updateNoRoom: "Оновлення не встановлено: у теці з файлом програми Flecten недостатньо вільного місця.",
    updateMoveToApplications: "Звідси оновлення встановити не можна. Перетягніть Flecten у «Програми» та відкрийте звідти.",
    hostBusy: "У старій версії Flecten ще триває фонова робота. Відкрийте Flecten знову, коли вона закінчиться.",
    hostIncompatible: "Фонова служба працює в іншій версії Flecten, несумісній із цією програмою. Оновіть Flecten або перезавантажте комп’ютер і відкрийте програму знову.",
  },
  ru: {
    updateNotWritable: "Обновление не установлено: Flecten не может записывать в папку, где лежит файл приложения. Перенесите файл в свою папку и попробуйте снова.",
    updateNoRoom: "Обновление не установлено: в папке с файлом приложения Flecten не хватает свободного места.",
    updateMoveToApplications: "Отсюда обновление установить нельзя. Перетащите Flecten в «Программы» и откройте оттуда.",
    hostBusy: "В старой версии Flecten ещё идёт фоновая работа. Откройте Flecten снова, когда она закончится.",
    hostIncompatible: "Фоновая служба работает в другой версии Flecten, несовместимой с этим приложением. Обновите Flecten или перезагрузите компьютер и откройте приложение снова.",
  },
};

/** What the shell itself tells the window, in the language of the window. */
export function messageCopy(locale) {
  return Object.hasOwn(messages, locale) ? messages[locale] : messages.en;
}

export function updateDialogCopy(locale) {
  return Object.hasOwn(updates, locale) ? updates[locale] : updates.en;
}

export function dialogCopy(locale) {
  return Object.hasOwn(copies, locale) ? copies[locale] : copies.en;
}

export function isDialogLocale(value) {
  return typeof value === "string" && Object.hasOwn(copies, value);
}

export function registerLocaleIpc(ipcMain, isTrusted, onLocale) {
  ipcMain.on("window:locale", (event, locale) => {
    if (isTrusted(event) && isDialogLocale(locale)) onLocale(locale);
  });
}

/** `discarding` says that the person already agreed to lose the unsaved files. */
export function registerCloseConfirmation(win, dialog, locale, discarding = () => false) {
  win.webContents.on("will-prevent-unload", (event) => {
    if (discarding()) return event.preventDefault();
    const choice = dialog.showMessageBoxSync(win, {
      type: "question",
      ...dialogCopy(locale()),
      defaultId: 0,
      cancelId: 0,
      noLink: true,
    });
    if (choice === 1) event.preventDefault();
  });
}
