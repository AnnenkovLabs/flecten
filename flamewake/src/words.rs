//! What the core says to the user.

use crate::pen::Lang;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    NoKey,
    BadKey,
    BadProvider,
    Limit,
    NoEars,
    NoStudy,
    Downloading,
    Stopped,
    MicSilent,
    NotTypedBusy,
    NotTypedGone,
    NotTypedLocked,
    NotTyped,
    Offline,
    Lost,
    NoMic,
    NoHands,
    Running,
    Stuck,
    Dark,
    Blind,
    NoSettings,
    Behind,
}

pub fn say(lang: Lang, word: Word) -> &'static str {
    use Word::*;
    let (ru, uk, en) = match word {
        NoKey => ("Чтобы думать, мне нужна модель. Выберите её или добавьте ключ Fireworks в настройках.", "Щоб думати, мені потрібна модель. Виберіть її або додайте ключ Fireworks у налаштуваннях.", "To think I need a model. Choose one or add a Fireworks key in the settings."),
        BadKey => ("Fireworks не принимает этот ключ. Проверьте его в настройках.", "Fireworks не приймає цей ключ. Перевірте його в налаштуваннях.", "Fireworks does not accept this key. Check it in the settings."),
        BadProvider => ("Провайдер не принял вход. Проверьте его в настройках Flecten.", "Провайдер не прийняв вхід. Перевірте його в налаштуваннях Flecten.", "The provider did not accept the sign-in. Check it in the settings of Flecten."),
        Limit => ("Предел расходов на этот час достигнут. Его можно поднять в настройках.", "Межу витрат на цю годину досягнуто. Її можна підняти в налаштуваннях.", "The spending limit for this hour is reached. You can raise it in the settings."),
        NoEars => ("Чтобы слышать вас, нужна модель речи. Скачайте её в настройках.", "Щоб чути вас, потрібна модель мовлення. Завантажте її в налаштуваннях.", "To hear you I need the speech model. Download it in the settings."),
        NoStudy => ("В этой системе осмотреться пока не умею. Познакомимся по ходу дела.", "У цій системі роздивитися поки не вмію. Познайомимося під час роботи.", "I cannot look around on this system yet. We will get to know each other on the way."),
        Downloading => ("Скачиваю модель речи.", "Завантажую модель мовлення.", "Downloading the speech model."),
        Stopped => ("Загрузка остановлена. Следующая продолжит с того же места.", "Завантаження зупинено. Наступне продовжить з того самого місця.", "The download is stopped. The next one goes on from the same place."),
        MicSilent => ("Микрофон молчит. Проверьте, не выключен ли он в системе.", "Мікрофон мовчить. Перевірте, чи не вимкнений він у системі.", "The microphone is silent. Check that it is not muted in the system."),
        NotTypedBusy => ("Не вставил: вы печатали в этой программе. Вот что вы сказали:", "Не вставив: ви друкували в цій програмі. Ось що ви сказали:", "Not typed, you were typing in this program. This is what you said:"),
        NotTypedGone => ("Не вставил: окно или поле пропало. Вот что вы сказали:", "Не вставив: вікно або поле зникло. Ось що ви сказали:", "Not typed, the window or the field is gone. This is what you said:"),
        NotTypedLocked => ("Не вставил: это поле пароля или экран заперт. Вот что вы сказали:", "Не вставив: це поле пароля або екран замкнений. Ось що ви сказали:", "Not typed, this is a password field or the screen is locked. This is what you said:"),
        NotTyped => ("Не вставил. Вот что вы сказали:", "Не вставив. Ось що ви сказали:", "Not typed. This is what you said:"),
        Offline => ("Модель не отвечает. Проверьте интернет и скажите ещё раз.", "Модель не відповідає. Перевірте інтернет і скажіть ще раз.", "The model does not answer. Check the internet and say it again."),
        Lost => ("Связь с рабочим столом потеряна. Запустите Flamewake заново.", "Зв'язок зі стільницею втрачено. Запустіть Flamewake знову.", "The connection to the desktop is lost. Start Flamewake again."),
        NoMic => ("Не слышу микрофон. Выберите другой в настройках.", "Не чую мікрофон. Виберіть інший у налаштуваннях.", "I cannot hear the microphone. Choose another one in the settings."),
        NoHands => ("Пока не могу работать на этом рабочем столе. Загляните в настройки.", "Поки не можу працювати на цій стільниці. Зазирніть у налаштування.", "I cannot work on this desktop yet. Look into the settings."),
        Running => ("Flamewake уже запущен отдельно. Закройте его и снова включите Flamewake.", "Flamewake вже запущено окремо. Закрийте його й знову ввімкніть Flamewake.", "Flamewake is already running on its own. Quit it and turn Flamewake on again."),
        Stuck => ("Экран не меняется, что бы я ни делал. Подскажите, как лучше.", "Екран не змінюється, хоч що б я робив. Підкажіть, як краще.", "The screen does not change whatever I do. Tell me a better way."),
        Blind => ("На этом компьютере нельзя рисовать поверх экрана, поэтому огня на нём не будет. Просите как обычно.", "На цьому комп'ютері не можна малювати поверх екрана, тому вогню на ньому не буде. Просіть як завжди.", "This computer cannot draw over the screen, so you will not see the fire there. Ask me as usual."),
        Dark => ("Не вижу экран.", "Не бачу екран.", "I cannot see the screen."),
        Behind => ("Не успеваю распознавать, поэтому закрыл микрофон. Уже сказанное дослушаю.", "Не встигаю розпізнавати, тому закрив мікрофон. Уже сказане дослухаю.", "I cannot keep up with your speech, so I closed the microphone. What you already said I will still hear."),
        NoSettings => ("Не могу прочитать файл настроек, поэтому не знаю, какие программы скрывать, и за компьютер не берусь. Исправьте файл и включите меня заново.", "Не можу прочитати файл налаштувань, тому не знаю, які програми приховувати, і за комп'ютер не берусь. Виправте файл і ввімкніть мене знову.", "I cannot read my settings file, so I do not know which programs to hide and will not touch the computer. Fix the file and turn me on again."),
    };
    match lang {
        Lang::Ru => ru,
        Lang::Uk => uk,
        Lang::En => en,
    }
}
