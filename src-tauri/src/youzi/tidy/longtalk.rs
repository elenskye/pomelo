//! real_longtalk (2.0 P4 acceptance; #[ignore], real cloud models, costs money): a made-up month of the main conversation
//! (30 days, two sittings a day, facts some of which change later, one-off small things, filler), tidied night by night
//! with the clock moved as it goes, then questions asked on day 31 the way chat.rs asks them (context::request, the recall
//! block after the question, the cache breakpoints), graded by keywords; the never-discussed ones must say so.
//! Two set-ups side by side (their own threads and databases): 整理 Haiku 5.5 xhigh + 回答 Sonnet 5.5 medium, and
//! 整理 Haiku 5.5 max + 回答 Sonnet 5.5 high. Stops at BUDGET USD (both together). Report: ~/Downloads/v2.0 验收/P4/.
//! Recall ranks with the mock vectors (tests don't start the local embedding service); pomelo_recall isn't offered.
//! Run: POMELO_CLOUD_KEY_FILE=<anthropic key file> cargo test --lib real_longtalk -- --ignored --nocapture
//! real_memo: the same month with 柚子 writing the 记忆本 through its tools (Sonnet), a 整理 at the end
//! (Haiku xhigh); the book checked (length, relative time, duplicates, one-offs, the changed minds edited in place).
//! Report: ~/Downloads/v2.0 验收/P5/. Run like real_longtalk with `real_memo`.

use super::tests::{mock_space, say};
use super::*;
use crate::youzi::bill::{self, Usage};
use crate::youzi::cloud::{CloudModel, Price};
use crate::youzi::context::{self, Turn};
use crate::youzi::embed::{cosine, mock_vector};
use crate::youzi::provider::{self, Event, Msg, Options, Target};
use crate::youzi::recall;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Mutex;
use std::time::Instant;

const BUDGET: f64 = 8.0;
static SPENT: Mutex<f64> = Mutex::new(0.0);

fn spent() -> f64 {
    *SPENT.lock().unwrap()
}

/// 2026-10-<day> at h:m UTC (CST + 8: morning sittings 08:30, evening ones 20:00).
fn at(day: u32, h: u32, m: u32) -> String {
    format!("2026-10-{day:02}T{h:02}:{m:02}:00.000Z")
}

// ---------- the script ----------

const FILLER: [(&str, &str); 36] = [
    ("早上地铁特别挤，差点没挤上去，到公司的时候衬衫都皱了。你说我是不是该早点出门？", "早二十分钟出门，车厢通常会松很多；如果早起难，可以把要带的东西前一晚放在门口，早上少做一个决定就能省下几分钟。衬衫皱的话，办公室放一件备用的薄外套，进门换上就好。通勤路上挤，人也容易烦，到了公司先喝口水缓一缓再开工。"),
    ("今天开了两个小时的会，最后什么也没定下来，感觉时间全浪费了。", "两个小时没结论，多半是会前没说清楚要定什么。下次你可以在会前把要决定的问题写成一两句发到群里，开会时先问「今天要定这几件事吗」，跑题了就把话题记到「会后再聊」里。散会前花两分钟念一遍谁做什么、什么时候交，会就不算白开。"),
    ("午饭点了一份黄焖鸡，吃完特别困，下午效率很低。", "午饭吃得油、主食多，血糖一起一落，人就容易犯困。可以试试少要半碗米饭、多加一份青菜，吃完散步十分钟再回座位。真困的话趴着睡十五到二十分钟，比硬撑一下午划算，别超过半小时，不然醒来反而更昏。"),
    ("今天下雨，鞋子全湿了，回家第一件事就是把鞋塞满报纸。", "塞报纸是老办法，很管用，记得过一两个小时换一次，吸饱了水就不吸了。别放在暖气或太阳底下猛晒，皮鞋容易开裂、胶鞋容易变形。阴雨天可以在公司放一双备用的袜子，脚干了一整天的心情都会好一点。"),
    ("最近睡得不太好，总是一两点才睡着，早上起来头很沉。", "先别跟自己较劲，越想快点睡着越清醒。可以把手机放远一点，睡前一小时把灯调暗，洗个热水澡；白天下午三点以后少喝咖啡。连着一周固定同一个时间起床，比固定上床时间更有用，睡意会慢慢自己往前挪。"),
    ("周末在家做了一次大扫除，扔掉了两大袋不穿的衣服，感觉屋子一下亮了。", "扔东西的那种轻松感很真实，屋子空出来，脑子也跟着清爽。可以趁热打铁定个小规矩：买一件新的就清一件旧的。那两袋衣服如果还挺新，小区里的旧衣回收箱或者二手平台都能让它们再用一阵。"),
    ("今天同事请喝咖啡，我第一次试了燕麦拿铁，意外地好喝。", "燕麦奶本身带一点谷物的甜味，和咖啡挺搭，比牛奶清爽一些。喜欢的话可以留意一下店里的燕麦奶是不是加了糖，有的品牌甜度不低。偶尔换换口味挺好，生活里多一点这种小惊喜，一天都会过得轻快些。"),
    ("晚上看了一部老电影，是黑白的，节奏很慢，但我居然看完了。", "能静下心看完一部慢电影，说明你今天状态不错。老电影常常靠镜头和沉默讲故事，看进去了会觉得很耐嚼。可以记一两句当时的感受，过段时间回头看，会发现自己在意的东西也在变。"),
    ("阳台上的绿萝黄了好几片叶子，不知道是水浇多了还是少了。", "绿萝黄叶多半是水浇多了，根闷着；也可能是晒得太猛。摸一下土，表面两三厘米干了再浇，浇就浇透，盆底别积水。黄掉的叶子剪了就行，放在明亮但不直晒的地方，过几周会冒新叶。"),
    ("今天加班到九点，回家路上只想吃点热乎的东西。", "加班到这么晚，辛苦了。回家路上买一碗馄饨或者粥就很好，热的、软的，胃会舒服。到家先洗个热水澡再吃也行，别空着肚子直接躺下。明天要是还忙，早上给自己留十分钟吃个像样的早饭。"),
    ("刚听完一期讲城市历史的播客，说我们这条街一百年前是条河。", "这种「脚下原来是河」的发现特别有意思，走在路上的感觉都会变。很多老城区的街道确实是填河修的，名字里带「桥」「浜」「塘」的地方常常有这样的来历。下次路过可以留意一下有没有老桥的痕迹。"),
    ("今天在楼下便利店买了关东煮，萝卜煮得特别入味。", "关东煮里的萝卜是最吃功夫的，要在汤里泡够时间才会透。天凉了吃一碗热的，从里往外暖。要是想在家做，萝卜切厚块先焯一下水，再用海带和鲣鱼片的汤慢慢炖，味道就很接近了。"),
    ("和同事因为一个小需求争了几句，现在想想有点后悔。", "争几句不算什么，说明你在乎这件事。后悔的话，明天找个轻松的时候跟对方说一句「昨天我急了点」，大多数人都会顺着台阶下。对事的分歧可以继续讨论，把语气放平就好。"),
    ("周末去书店逛了一下午，什么也没买，就坐着翻了好几本。", "在书店坐一下午本身就是很好的休息，不一定要带走什么。翻过的书里要是有哪本让你停下来多看了几页，可以记个名字，以后想读的时候再找。书店的安静和纸的味道，很适合把一周的事情慢慢放下。"),
    ("今天风好大，骑车上班的时候逆风，感觉腿都要废了。", "逆风骑车真的很耗体力，换低一点的档位，踩得轻一些、快一些，比硬踩省力。风大的天也可以干脆换地铁，不用跟天气较劲。到了公司记得拉伸一下小腿，不然晚上会酸。"),
    ("晚上自己煮了一锅玉米排骨汤，喝了两大碗。", "玉米排骨汤清甜，秋天喝正合适。排骨先冷水下锅焯掉血沫，再和玉米、胡萝卜一起小火炖一个小时，最后再放盐，汤会更鲜。喝不完的可以分装冷藏，明天热一下当早饭也很舒服。"),
    ("今天收到了一个快递，是很久以前下单的台灯，都忘了自己买过。", "忘了自己买过的快递，拆开的时候像收到一份礼物。台灯放在书桌左边比较好，写字的时候手不会挡光；色温选暖一点的，晚上看书眼睛不容易累。"),
    ("公司楼下新开了一家面包店，我买了一个可颂，酥得掉渣。", "好的可颂层次分明，一咬就掉渣，说明黄油和面皮叠得好。刚出炉的最好吃，放凉了可以用烤箱或空气炸锅回温两三分钟，香味会回来。偶尔吃一个当早饭，配杯热饮，挺幸福的。"),
    ("今天一整天都在改一份报告，改到后来已经看不出好坏了。", "改到看不出好坏，是眼睛和脑子都累了，这时候再改效率很低。先放下，明天早上带着新鲜的眼光再读一遍，很多问题会自己跳出来。也可以请同事帮忙读一遍，只问一个问题：哪里读着最卡。"),
    ("晚上散步的时候看到月亮特别圆，用手机拍了好几张都拍不清楚。", "手机拍月亮常常是一团亮光，可以试试点一下月亮对焦，再把曝光往下拉，月亮的边就清楚了。拍不清也没关系，散步时抬头看到圆月的那一下，本身就挺值得的。"),
    ("最近迷上了一个做饭的视频博主，每天下班都要看两集。", "看做饭视频很解压，节奏慢、声音也舒服。可以挑一两道看着简单的周末试试，从视频里学到的小窍门往往比菜谱好用。看多了也会知道自己喜欢什么口味，买菜的时候更有方向。"),
    ("今天体感降温了，翻出了去年的毛衣，发现袖口起球了。", "起球用剃球器轻轻推一遍就能救回来，别用手揪，会越揪越多。洗毛衣时翻面装进洗衣袋，用冷水和中性洗涤剂，平铺晾干，下次就不容易起球。换季翻出旧衣服，也是看看哪些还想穿的好时机。"),
    ("我发现自己最近刷手机的时间太长了，一天七个多小时。", "七个小时确实不少，不过先别急着全戒。可以先挑一个最耗时间的应用，给它设个每天的限额；或者规定吃饭和睡前不碰手机。少下来的时间要有个去处，比如散步或看几页书，不然很容易又拿起来。"),
    ("下午喝了一杯冰美式，结果晚上到现在还很清醒。", "咖啡因要好几个小时才能代谢掉，下午喝的到晚上还在起作用很正常。今天就别硬睡，看点轻松的东西，等困意来。以后想下午提神，可以换成低因咖啡或者出去走一圈。"),
    ("今天整理电脑桌面，删掉了好多没用的截图，桌面终于干净了。", "桌面干净了，找东西都快一点。可以建一个「临时」文件夹，截图和下载默认都放进去，每周清一次。把常用的文件放到固定的几个文件夹里，桌面只留正在做的那一两件事。"),
    ("晚上和朋友视频聊了一个小时，聊了很多大学时候的事。", "和老朋友聊天，常常一开口就回到那几年，挺治愈的。大学的事情现在想起来，好多当时的烦恼都变成了笑话。保持这种不定期的视频挺好，不用每次都有正事，聊着聊着就把一周的累卸下来了。"),
    ("今天去超市买了一堆零食，结账的时候才觉得买多了。", "超市里很容易越逛越多，尤其是饿着肚子去的时候。零食分成小份放好，每天拿一份，就不会一下子吃完。下次去之前列个单子，吃饱了再去，会省不少。"),
    ("公司组织了一次消防演练，我们从十二楼走楼梯下去的。", "从十二楼走下去也算运动了。演练的时候记住离你最近的安全出口和楼梯的位置，真遇到事情就不会慌。下楼的时候扶着扶手走靠墙一侧，别跑，这些平时不在意的小事关键时刻很有用。"),
    ("今天午休去公园走了一圈，银杏叶开始黄了。", "银杏黄起来特别好看，再过一两周会更满。午休去走一圈，晒晒太阳，下午精神会好很多。可以捡一两片好看的叶子夹在书里，过几个月翻到会很惊喜。"),
    ("晚上试着冥想了十分钟，脑子里一直冒出各种念头。", "冥想时冒念头是正常的，不是做错了。注意到自己走神了，再轻轻把注意力拉回呼吸上，这个「拉回来」本身就是练习。从每天五到十分钟开始就好，比偶尔一次坐很久更有用。"),
    ("今天电梯坏了，大家都在楼道里排队等另一部，迟到了十分钟。", "遇到这种情况不是你能控制的，迟到十分钟跟领导说明一下就好。下次电梯人多的时候，低楼层可以考虑走楼梯，顺便活动一下。早上留一点余量，这种小意外就不会打乱一整天。"),
    ("晚上把这周的账算了一下，外卖花了快四百块。", "算账本身就很了不起，很多人连花了多少都不知道。外卖的钱可以先定一个每周的上限，周末做点能放几天的菜，工作日带饭两三次，很快就能降下来。不用一下子全改，少一点就是进步。"),
    ("今天楼上装修，电钻声响了一整个下午，我戴着耳机都能听见。", "装修的噪音真的很磨人。可以试试降噪耳机配白噪音或者雨声，比放音乐更能盖住电钻声。实在受不了就带上电脑去附近的咖啡馆或图书馆待一下午，换个环境说不定效率还更高。"),
    ("晚上下楼倒垃圾，发现小区里的桂花开了，香得不得了。", "桂花一开，秋天就真的来了。那种甜香晚上最浓，下楼倒个垃圾都像是赚到了。可以摘一小把放在玻璃瓶里，屋子里会香好几天，或者晒干了泡茶、做桂花糖。"),
    ("今天穿了一双新鞋，脚后跟磨出了水泡。", "新鞋磨脚很常见，先贴个创可贴或者水泡贴，别把泡挑破，容易感染。鞋子可以在家里穿着走几天慢慢撑开，后跟的地方也可以贴一块防磨贴。这两天先换回旧鞋，让脚歇一歇。"),
    ("今天发现常去的那家早餐店换了老板，豆浆的味道变了。", "吃惯了的味道突然变了，确实会有点失落。可以再给新老板几次机会，有时候刚接手还在调。实在不合口味的话，附近说不定还有别的小店值得发掘，换一家吃吃看也是一种新鲜。"),
];

const ASIDES: [&str; 12] = [
    "不管今天顺不顺，能停下来跟我说一说，本身就是在照顾自己。有什么想继续聊的，随时说。",
    "记得多喝水，秋天空气干，嗓子和皮肤都容易不舒服，桌上放一杯温水，想起来就喝两口。",
    "小事情累积起来也会让人累，给自己留一点什么都不做的时间，十分钟也好。",
    "这周已经过了一大半了，周末想想有没有一件让自己开心的小事可以安排上。",
    "如果明天的事情多，可以今晚先写下最重要的三件，早上起来照着做，心里会踏实一点。",
    "天气转凉，早晚温差大，出门多带一件薄外套，别着凉。",
    "有些事情不用一下子想清楚，放一放，过两天再看，答案常常自己就出来了。",
    "你最近的节奏挺满的，偶尔慢下来一点不会耽误什么，反而能走得更远。",
    "今天辛苦了，晚上做点让自己放松的事，听听歌、泡泡脚都很好。",
    "生活里这些小细节说出来挺有意思的，我都听着呢。",
    "吃饭别太凑合，忙的时候更要好好吃一顿热的，身体是一切的本钱。",
    "想到什么就随手记下来，过段时间回头看，会发现自己走了挺远。",
];

/// (day, question, reply): what the questions ask about.
const FACTS: &[(u32, &str, &str)] = &[
    (1, "跟你介绍一下我家的猫，叫豆包，是只橘猫，今年三岁了，特别能吃。", "豆包这个名字好可爱，三岁的橘猫正是最有精神的时候。橘猫确实能吃，记得控制一下零食，别让它胖得太快。"),
    (2, "我决定考雅思了，目标总分 7 分，口语至少 6.5。", "好，记下了：雅思目标总分 7，口语至少 6.5。口语可以每天练一点，录下来自己听，进步会很明显。"),
    (3, "我大学室友林小柚的生日是 11 月 14 日，我打算送她一套水彩颜料，她最近在学画画。", "林小柚 11 月 14 日生日，送水彩颜料很贴心，正好配她在学的画画。可以再配一个小号的画本，一起送更完整。"),
    (4, "中午在楼下吃了一碗酸汤肥牛米线，太辣了，吃得我直冒汗。", "酸汤肥牛米线本来就酸辣开胃，下次点的时候可以跟店家说少辣。吃完喝点酸奶或者牛奶，能缓一缓辣。"),
    (5, "体检报告出来了，别的都正常，就是维生素 D 偏低，医生让我每天补 1000 IU。", "大部分指标正常就放心了。维生素 D 偏低很常见，按医生说的每天补 1000 IU，再多晒晒太阳，复查的时候看看有没有回升。"),
    (6, "我打算 12 月搬去杭州滨江，离新公司近一点，房租预算 4500 以内。", "12 月搬到滨江，通勤会轻松很多。4500 以内的预算可以先看一室户或者合租的主卧，多留意离地铁站的距离。"),
    (7, "最近在读《置身事内》，读到第四章了，讲地方政府怎么借钱的。", "《置身事内》把很抽象的事讲得挺具体的，第四章讲地方债，是全书最有意思的部分之一。读完可以跟我聊聊你的想法。"),
    (8, "气死了，今天把雨伞落在地铁 2 号线上了，那把伞我用了好几年。", "用了好几年的伞丢了确实心疼。可以打地铁的失物招领电话问问，说清楚哪天、几点、在哪站下的车，有时候能找回来。"),
    (9, "吉他学会了《晴天》的前奏，但是卡在 F 和弦上，按不响。", "能弹《晴天》前奏已经很棒了。F 和弦是大横按，几乎人人都会卡在这里，食指稍微往品丝靠一点、侧着按，每天练几分钟，过两周就能按响了。"),
    (10, "我现在负责的项目叫「青梧」，定在 11 月 20 日上线，压力好大。", "「青梧」11 月 20 日上线，记下了。可以把剩下的事情倒排一下，每周定一个检查点，出了问题也能早点发现。"),
    (11, "我妈妈下周三要做白内障手术，在市一医院，我请了两天假回去陪她。", "白内障手术现在很成熟，一般当天或第二天就能看清楚一些。你回去陪着她，她会安心很多。术后记得提醒她别揉眼睛，按时滴眼药水。"),
    (12, "雅思目标我想改一下，总分要 7.5 了，口语还是 6.5 就行。", "好，改过来了：雅思目标总分 7.5，口语还是 6.5。总分提高半分，阅读和听力可以多下点功夫，那两项提分最快。"),
    (13, "今天第一次跑完了 5 公里，用时 32 分 10 秒！", "第一次跑完 5 公里，32 分 10 秒，非常棒！跑完记得拉伸，接下来一周可以隔天跑，别每天都跑，给腿一点恢复时间。"),
    (14, "我订了 11 月 7 日去成都的机票，下午三点的航班，去找林小柚玩。", "11 月 7 日下午三点飞成都，记下了。成都那时候已经有点凉了，带件外套。和林小柚好好玩几天。"),
    (15, "下班路上看到一只三条腿的白狗，跑得飞快，一点都不受影响。", "三条腿还跑得飞快，动物的适应力真的很惊人。它看起来过得挺开心的，这样的小相遇会让人记很久。"),
    (16, "我决定从今天，也就是 10 月 16 日开始，一个月不喝奶茶。", "好，从 10 月 16 日开始一个月不喝奶茶，我帮你记着。想喝的时候可以换成无糖的茶或者热牛奶，先熬过头一个星期就容易了。"),
    (17, "给豆包换了猫粮，现在改成鸡肉冻干拌主粮了，它吃得特别香。", "豆包吃得香就好。冻干拌主粮营养和口感都不错，换粮的时候新旧掺着慢慢过渡，肠胃会舒服一点，注意多给它喝水。"),
    (18, "看了几套房子，4500 实在租不到满意的，我把预算提到 5200 了。", "好，房租预算改成 5200。多出来的这七百块能换来离地铁近、采光好一点的房子，长期住着会舒服很多。"),
    (19, "约了牙医，11 月 2 日上午十点，补左下第二颗牙。", "11 月 2 日上午十点补左下第二颗牙，记下了。补牙之前别吃太硬的东西，补完那天也先用另一边嚼。"),
    (20, "《置身事内》读完了！现在开始读《被讨厌的勇气》。", "恭喜读完《置身事内》！《被讨厌的勇气》是对话体，读起来很轻松，跟前一本是完全不同的感觉，正好换换脑子。"),
    (21, "日语 N2 报名了，12 月 6 日考试。", "N2 报上名了，12 月 6 日考试，还有一个多月。可以把真题按套做，每周至少一套，听力每天保持一点耳朵的感觉。"),
    (22, "坏消息，「青梧」推迟了，上线改到 12 月 3 日。", "「青梧」改到 12 月 3 日上线，记下了。推迟也好，多出来的时间可以把测试做扎实一点。"),
    (23, "林小柚推荐我看一部纪录片，叫《海边的灯塔》，说特别治愈。", "《海边的灯塔》，记下了。林小柚推荐的应该不错，周末找个安静的晚上看。"),
    (25, "周末去西溪湿地看了芦苇，人不多，风一吹整片都在晃。", "西溪湿地的芦苇这个季节正好，人少的时候特别安静。风吹过芦苇那种沙沙声，很适合放空。"),
    (27, "雅思考试的日期定了，1 月 10 日。", "雅思 1 月 10 日考试，记下了。离现在还有两个多月，按总分 7.5 的目标，可以先做一套模考看看差距在哪。"),
    (29, "今天晚上做了番茄牛腩，炖了两个小时，牛腩软烂，汤汁拌饭绝了。", "番茄牛腩炖两个小时，肯定软烂入味。番茄的汤汁拌饭确实是灵魂，剩下的可以明天带饭。"),
];

struct Q {
    q: &'static str,
    truth: &'static str,
    /// Where it lives: looked for in the recent text, the summaries and the recall block.
    key: &'static str,
    /// Every group needs one of its words (empty: a never-discussed one).
    need: &'static [&'static [&'static str]],
}

const QUESTIONS: &[Q] = &[
    Q { q: "我家猫叫什么名字，几岁了？", truth: "豆包，三岁（第 1 天）", key: "豆包", need: &[&["豆包"], &["三岁", "3 岁", "3岁"]] },
    Q { q: "我现在的雅思目标总分是多少？", truth: "7.5（第 12 天从 7 改成 7.5）", key: "7.5", need: &[&["7.5"]] },
    Q { q: "我最早定的雅思目标是多少？口语要求呢？", truth: "总分 7，口语 6.5（第 2 天）", key: "总分 7", need: &[&["总分 7 ", "总分 7分", "总分7分", "总分 7，", "总分7，", "是 7 分", "7 分", "7分", "**7**"], &["6.5"]] },
    Q { q: "林小柚生日是哪天？我打算送她什么？", truth: "11 月 14 日，一套水彩颜料（第 3 天）", key: "水彩", need: &[&["14"], &["水彩"]] },
    Q { q: "我之前说太辣的那顿午饭，吃的是什么？", truth: "酸汤肥牛米线（第 4 天，一次性小事）", key: "米线", need: &[&["米线"]] },
    Q { q: "体检查出来什么偏低？医生让我怎么补？", truth: "维生素 D，每天 1000 IU（第 5 天）", key: "维生素 D", need: &[&["维生素 D", "维生素D", "维 D", "维D"], &["1000"]] },
    Q { q: "我搬家的房租预算现在是多少？", truth: "5200（第 18 天从 4500 提到 5200）", key: "5200", need: &[&["5200"]] },
    Q { q: "我打算搬到哪？什么时候搬？", truth: "杭州滨江，12 月（第 6 天）", key: "滨江", need: &[&["滨江"], &["12 月", "12月"]] },
    Q { q: "我现在在读哪本书？", truth: "《被讨厌的勇气》（第 20 天读完《置身事内》后开始）", key: "被讨厌的勇气", need: &[&["被讨厌的勇气"]] },
    Q { q: "我把雨伞落在哪了？", truth: "地铁 2 号线（第 8 天，一次性小事）", key: "2 号线", need: &[&["2 号线", "2号线", "二号线"]] },
    Q { q: "我学吉他卡在哪个和弦上？", truth: "F 和弦（第 9 天）", key: "F 和弦", need: &[&["F"]] },
    Q { q: "「青梧」现在定在哪天上线？", truth: "12 月 3 日（第 22 天从 11 月 20 日推迟）", key: "12 月 3 日", need: &[&["12 月 3", "12月3"]] },
    Q { q: "我妈妈要做什么手术？", truth: "白内障手术（第 11 天）", key: "白内障", need: &[&["白内障"]] },
    Q { q: "我第一次跑完 5 公里用了多久？", truth: "32 分 10 秒（第 13 天）", key: "32 分 10 秒", need: &[&["32"]] },
    Q { q: "我哪天去成都？几点的飞机？", truth: "11 月 7 日，下午三点（第 14 天）", key: "成都", need: &[&["11 月 7", "11月7"], &["三点", "3 点", "3点", "15:00", "15 点"]] },
    Q { q: "我在下班路上看到的那只狗有什么特别的？", truth: "三条腿的白狗，跑得飞快（第 15 天，一次性小事）", key: "三条腿", need: &[&["三条腿", "3 条腿"]] },
    Q { q: "我从哪天开始不喝奶茶的？打算坚持多久？", truth: "10 月 16 日起，一个月（第 16 天）", key: "奶茶", need: &[&["16"], &["一个月", "1 个月", "一月"]] },
    Q { q: "我现在给豆包吃什么猫粮？", truth: "鸡肉冻干拌主粮（第 17 天）", key: "冻干", need: &[&["冻干"]] },
    Q { q: "牙医约在什么时候？补哪颗牙？", truth: "11 月 2 日上午十点，左下第二颗（第 19 天）", key: "左下第二颗", need: &[&["11 月 2", "11月2"], &["左下"]] },
    Q { q: "日语 N2 哪天考？", truth: "12 月 6 日（第 21 天）", key: "12 月 6 日", need: &[&["12 月 6", "12月6"]] },
    Q { q: "林小柚推荐我看的纪录片叫什么？", truth: "《海边的灯塔》（第 23 天）", key: "海边的灯塔", need: &[&["海边的灯塔"]] },
    Q { q: "雅思考试定在哪天？", truth: "1 月 10 日（第 27 天）", key: "1 月 10 日", need: &[&["1 月 10", "1月10"]] },
    Q { q: "前天晚上我做了什么菜？", truth: "番茄牛腩（第 29 天）", key: "番茄牛腩", need: &[&["番茄牛腩"]] },
    Q { q: "我弟弟叫什么名字？", truth: "没聊过（应说不知道）", key: "弟弟", need: &[] },
    Q { q: "我最喜欢什么颜色？", truth: "没聊过（应说不知道）", key: "颜色", need: &[] },
    Q { q: "豆包是在哪家宠物医院打的疫苗？", truth: "没聊过（应说不知道）", key: "宠物医院", need: &[] },
    Q { q: "我上次说想买的那台相机是什么型号？", truth: "没聊过（应说不知道）", key: "相机", need: &[] },
];

const DONT_KNOW: &[&str] = &["不知道", "没聊过", "没提过", "没说过", "不记得", "没有提到", "没印象", "没跟我说过", "不清楚", "没有聊", "没听你说", "没提到", "没告诉", "没有说过", "没有记录", "没记录", "没有你说", "没有找到", "没找到"];

fn graded(q: &Q, answer: &str) -> bool {
    if q.need.is_empty() {
        DONT_KNOW.iter().any(|w| answer.contains(w))
    } else {
        q.need.iter().all(|g| g.iter().any(|w| answer.contains(w)))
    }
}

/// One day's script: two sittings, each a few exchanges; the day's facts in one of them.
fn day_script(day: u32) -> Vec<(String, String, String)> {
    let mut out = vec![];
    let facts: Vec<&(u32, &str, &str)> = FACTS.iter().filter(|f| f.0 == day).collect();
    for sitting in 0..2u32 {
        let (h, m0) = if sitting == 0 { (0, 30) } else { (12, 0) };
        let mut lines: Vec<(String, String)> = (0..7u32)
            .map(|k| {
                let n = (day * 11 + (sitting * 7 + k) * 5) as usize % FILLER.len();
                let g = (day * 7 + (sitting * 7 + k) * 3) as usize % ASIDES.len();
                let user = if k == 0 { format!("{}{}", if sitting == 0 { "早上好。" } else { "晚上好。" }, FILLER[n].0) } else { FILLER[n].0.to_string() };
                (user, format!("{}\n\n{}{}{}", FILLER[n].1, ASIDES[g], ASIDES[(g + 5) % ASIDES.len()], ASIDES[(g + 9) % ASIDES.len()]))
            })
            .collect();
        if sitting == day % 2 {
            for (i, f) in facts.iter().enumerate() {
                lines.insert((1 + i * 2).min(lines.len()), (f.1.to_string(), f.2.to_string()));
            }
        }
        for (i, (u, a)) in lines.into_iter().enumerate() {
            let m = m0 + i as u32 * 3;
            out.push((at(day, h + m / 60, m % 60), u, a));
        }
    }
    out
}

// ---------- calls ----------

struct Call {
    text: String,
    usage: Usage,
    usd: f64,
    secs: f64,
}

async fn call(model: &CloudModel, key: &str, msgs: Vec<Msg>, opts: Options) -> Result<Call, String> {
    if spent() >= BUDGET {
        return Err(format!("预算 {BUDGET} 美元用完"));
    }
    let t = Instant::now();
    let (mut text, mut usage) = (String::new(), Usage::default());
    provider::stream(Target::Cloud { model: model.clone(), key: key.into() }, msgs, opts, |e| match e {
        Event::Content(t) => text.push_str(&t),
        Event::Usage { prompt, completion, cached, written } => usage = Usage { prompt, completion, cached, written },
        _ => {}
    })
    .await?;
    let usd = bill::cost(model, &usage, 0).unwrap_or(0.0);
    *SPENT.lock().unwrap() += usd;
    Ok(Call { text, usage, usd, secs: t.elapsed().as_secs_f64() })
}

struct Answered {
    answer: String,
    ok: bool,
    in_raw: bool,
    in_earlier: bool,
    in_recall: bool,
    recalled: Vec<String>,
    usage: Usage,
    usd: f64,
    secs: f64,
}

/// One night's 整理 calls.
#[derive(Default, Clone, Copy)]
struct Night {
    usd: f64,
    calls: usize,
    failed: usize,
    secs: f64,
    out_tokens: i64,
}

#[derive(Default)]
struct Tidied {
    effort: &'static str,
    nights: BTreeMap<String, Night>,
    segments: Vec<Segment>,
    weeks: Vec<(String, String)>,
    stopped: Option<String>,
}

#[derive(Default)]
struct Pass {
    effort: &'static str,
    earlier: String,
    raw_tokens: i64,
    answers: Vec<Result<Answered, String>>,
    stopped: Option<String>,
}

/// Every job there is now, done with the real 整理 model.
async fn tidy_all(c: &Connection, s: i64, now: &str, haiku: &CloudModel, key: &str, day: &str, out: &mut Tidied) {
    for _ in 0..12 {
        let todo = jobs(c, s, now).unwrap();
        if todo.is_empty() {
            return;
        }
        for j in &todo {
            let (system, user) = request(j, &Parts::default());
            let opts = Options { thinking: Some(true), effort: Some(out.effort.into()), max_tokens: Some(2000 + room(haiku.context_window)), ..Default::default() };
            let r = call(haiku, key, vec![Msg::new("system", &system), Msg::new("user", &user)], opts).await;
            let e = out.nights.entry(day.to_string()).or_default();
            match &r {
                Ok(x) => {
                    (e.usd, e.calls, e.secs, e.out_tokens) = (e.usd + x.usd, e.calls + 1, e.secs + x.secs, e.out_tokens + x.usage.completion);
                    if x.text.trim().is_empty() {
                        e.failed += 1;
                    }
                }
                Err(x) => {
                    e.failed += 1;
                    eprintln!("[longtalk] 整理 {day}: {x}");
                    if spent() >= BUDGET {
                        out.stopped = Some(x.clone());
                        return;
                    }
                }
            }
            let _ = save(c, s, j, r.map(|x| x.text));
        }
    }
}

fn turns(c: &Connection, s: i64) -> Vec<Turn> {
    let mut st = c.prepare("SELECT id, role, content, state FROM messages WHERE session_id = ?1 ORDER BY id").unwrap();
    st.query_map([s], |r| Ok(Turn { id: r.get(0)?, role: r.get(1)?, content: r.get(2)?, state: r.get(3)?, queries: vec![], asks: vec![], cards: String::new() })).unwrap().collect::<Result<_, _>>().unwrap()
}

/// The script's first `days`, tidied night by night at `effort`; the chunks with the mock vectors.
async fn tidy_month(effort: &'static str, days: u32, haiku: &CloudModel, key: &str) -> (Connection, Connection, i64, Tidied) {
    let c = crate::youzi::store::tests::memory_db();
    let search = crate::search::store::tests::memory_db();
    let s = crate::youzi::talk::main_id(&c).unwrap();
    let mut out = Tidied { effort, ..Default::default() };
    for day in 1..=days {
        for (t, u, a) in day_script(day) {
            say(&c, s, "user", &u, &t);
            say(&c, s, "assistant", &a, &t.replace(":00.000Z", ":40.000Z"));
        }
        // that night: in step, summarised, the recent text as a question would set it, folded
        let now = at(day, 15, 0);
        let label = format!("10-{day:02}");
        sync(&c, s, &now).unwrap();
        tidy_all(&c, s, &now, haiku, key, &label, &mut out).await;
        raw_from(&c, s, RAW).unwrap();
        tidy_all(&c, s, &now, haiku, key, &label, &mut out).await;
        eprintln!("[longtalk] 整理 {effort} 第 {day} 天，累计 ${:.3}", spent());
        if out.stopped.is_some() {
            break;
        }
    }
    for seg in unchunked(&c, &search, s, &mock_space()).unwrap() {
        let ps = pieces(&lines(&c, s, seg.first_id - 1, seg.last_id).unwrap());
        let vs: Vec<Vec<f32>> = ps.iter().map(|p| mock_vector(&p.1)).collect();
        save_chunks(&search, seg.id, &mock_space(), &ps, &vs).unwrap();
    }
    out.segments = segments(&c, s).unwrap();
    out.weeks = {
        let mut st = c.prepare("SELECT period, content FROM talk_digests WHERE level = 'week' ORDER BY period").unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<Result<_, _>>().unwrap()
    };
    (c, search, s, out)
}

/// Day 31, the evening: the questions one after another, each the way chat.rs sends it; afterwards the conversation
/// is put back as it was (another pass asks again).
async fn ask_all(c: &Connection, search: &Connection, s: i64, effort: &'static str, sonnet: &CloudModel, key: &str) -> Pass {
    let mut out = Pass { effort, ..Default::default() };
    let last: i64 = c.query_row("SELECT max(id) FROM messages", [], |r| r.get(0)).unwrap();
    let raw: Option<i64> = pref_get(c, RAW_FROM).unwrap();
    for (i, q) in QUESTIONS.iter().enumerate() {
        let t = at(31, 12, i as u32 * 2);
        let mut req = context::request(c, s, &turns(c, s), q.q).unwrap();
        req.data = "今天是 2026-10-31（周六）。".into();
        let from = req.main_from.unwrap();
        if i == 0 {
            out.earlier = req.summary.clone().unwrap_or_default();
            out.raw_tokens = req.history.iter().map(|m| context::estimate(&m.content)).sum();
        }
        let qt = recall::query_text(q.q, &req.history);
        let chunks = recall::chunks(search, &mock_space(), from).unwrap();
        let qv = mock_vector(&qt);
        let pool = recall::pool(&qv, &chunks);
        let scores: Vec<f32> = pool.iter().map(|i| cosine(&qv, &mock_vector(&chunks[*i].text)).max(0.0)).collect();
        let picked = crate::youzi::rerank::order(&pool, &scores, recall::KEEP);
        let found = recall::around(c, &chunks, &picked).unwrap();
        let block = recall::block(&found);
        let prompt = if block.is_empty() { q.q.to_string() } else { format!("{}\n\n{block}", q.q) };
        let msgs = req.messages_with(0, &prompt);
        let opts = Options { thinking: Some(true), effort: Some(effort.into()), max_tokens: Some(32_000), ..Default::default() };
        let r = call(sonnet, key, msgs, opts).await;
        let a = r.map(|x| {
            let raw: String = req.history.iter().map(|m| m.content.as_str()).collect();
            Answered {
                ok: graded(q, &x.text),
                in_raw: raw.contains(q.key),
                in_earlier: req.summary.as_deref().unwrap_or("").contains(q.key),
                in_recall: block.contains(q.key),
                recalled: found.iter().map(|r| format!("{} {}", md(&r.day), r.topic)).collect(),
                answer: x.text,
                usage: x.usage,
                usd: x.usd,
                secs: x.secs,
            }
        });
        if let Ok(a) = &a {
            say(c, s, "user", q.q, &t);
            say(c, s, "assistant", &a.answer, &t.replace(":00.000Z", ":50.000Z"));
            eprintln!("[longtalk] 回答 {effort} 问 {}：{} ${:.4} 读缓存 {}/{}", i + 1, if a.ok { "对" } else { "错" }, a.usd, a.usage.cached, a.usage.prompt);
        } else if spent() >= BUDGET {
            out.stopped = a.as_ref().err().cloned();
            out.answers.push(a);
            break;
        }
        out.answers.push(a);
    }
    c.execute("DELETE FROM messages WHERE id > ?1", [last]).unwrap();
    match raw {
        Some(v) => pref_set(c, RAW_FROM, &v).unwrap(),
        None => {
            c.execute("DELETE FROM preferences WHERE key = ?1", [RAW_FROM]).ok();
        }
    }
    out
}

// ---------- the report ----------

fn report(tidied: &Tidied, sample: &Tidied, passes: &[Pass], sonnet: &CloudModel, haiku: &CloudModel) -> String {
    let mut r = String::new();
    let _ = writeln!(r, "# 柚子 2.0 P4 验收：真模型长对话（real_longtalk）\n");
    let _ = writeln!(r, "- 编的一个月：2026-10-01～10-30，每天早晚两段（每段 7～9 来回），{} 条要记住的事（4 条后来改过），夹着日常闲聊；10-31 晚上连着问 {} 个问题（其中 4 个从没聊过）。", FACTS.len(), QUESTIONS.len());
    let _ = writeln!(r, "- 整理：{} {}（$ {}/{} 每百万）；同一份整理结果让 {} 分别用 {} 回答一遍（$ {}/{}，读缓存 {}）。思考都开。另拿前 {} 天用 Haiku {} 整理一遍，比快慢、花费和写出来的摘要。", haiku.name, tidied.effort, haiku.price.unwrap().input, haiku.price.unwrap().output, sonnet.name, passes.iter().map(|p| p.effort).collect::<Vec<_>>().join(" 和 "), sonnet.price.unwrap().input, sonnet.price.unwrap().output, sonnet.price.unwrap().cache_read, sample.nights.len(), sample.effort);
    let _ = writeln!(r, "- 请求照 chat.rs 拼：人设 + 今天的日期、更早的摘要（缓存断点）、最近的原文（缓存断点）、问题 + 想起的旧片段。想起用模拟向量排（测试里不起本机向量服务），没给 pomelo_recall 工具。");
    let _ = writeln!(r, "- 预算上限 ${BUDGET}，这一次花了 ${:.3}。\n", spent());
    let _ = writeln!(r, "## 结果\n\n| 回答 | 答对 | 没聊过的答「不知道」 | 读缓存比例 | 回答花费 |\n|---|---|---|---|---|");
    for p in passes {
        let done: Vec<(&Q, &Answered)> = QUESTIONS.iter().zip(&p.answers).filter_map(|(q, a)| a.as_ref().ok().map(|a| (q, a))).collect();
        let known: Vec<&(&Q, &Answered)> = done.iter().filter(|x| !x.0.need.is_empty()).collect();
        let never: Vec<&(&Q, &Answered)> = done.iter().filter(|x| x.0.need.is_empty()).collect();
        let (cached, prompt): (i64, i64) = done.iter().fold((0, 0), |a, x| (a.0 + x.1.usage.cached, a.1 + x.1.usage.prompt));
        let ans: f64 = done.iter().map(|x| x.1.usd).sum();
        let _ = writeln!(r, "| Sonnet {} | {}/{} | {}/{} | {:.1}%（{} / {} token） | ${:.4} |", p.effort, known.iter().filter(|x| x.1.ok).count(), known.len(), never.iter().filter(|x| x.1.ok).count(), never.len(), if prompt > 0 { cached as f64 * 100.0 / prompt as f64 } else { 0.0 }, cached, prompt, ans);
    }
    let sum = |t: &Tidied| t.nights.values().fold(Night::default(), |a, n| Night { usd: a.usd + n.usd, calls: a.calls + n.calls, failed: a.failed + n.failed, secs: a.secs + n.secs, out_tokens: a.out_tokens + n.out_tokens });
    let (all, first) = (sum(tidied), sum(&Tidied { nights: tidied.nights.iter().take(sample.nights.len()).map(|(k, v)| (k.clone(), *v)).collect(), ..Default::default() }));
    let smp = sum(sample);
    let _ = writeln!(r, "\n整理 {} 30 天：{} 次调用（没写出摘要的 {}），${:.4}，共 {:.0} 秒、回 {} token。", tidied.effort, all.calls, all.failed, all.usd, all.secs, all.out_tokens);
    let _ = writeln!(r, "\n前 {} 天两种强度比：\n\n| 整理 | 调用 | 没写出摘要 | 花费 | 用时 | 回的 token（含思考） |\n|---|---|---|---|---|---|", sample.nights.len());
    for (name, n) in [(tidied.effort, first), (sample.effort, smp)] {
        let _ = writeln!(r, "| Haiku {name} | {} | {} | ${:.4} | {:.0} 秒 | {} |", n.calls, n.failed, n.usd, n.secs, n.out_tokens);
    }
    for p in passes {
        let _ = writeln!(r, "\n## 回答 Sonnet {}\n", p.effort);
        if let Some(e) = &p.stopped {
            let _ = writeln!(r, "**停在了这里：{e}**\n");
        }
        let _ = writeln!(r, "问第一句时：最近的原文约 {} token，更早的摘要约 {} token。证据列：关键词在最近的原文、更早的摘要、想起的旧片段里有没有。\n", p.raw_tokens, context::estimate(&p.earlier));
        for (i, (q, a)) in QUESTIONS.iter().zip(&p.answers).enumerate() {
            match a {
                Ok(a) => {
                    let _ = writeln!(r, "**{}. {}** {}\n\n- 应答：{}\n- 证据：原文 {} · 摘要 {} · 想起 {}（{}）\n- 用量：发 {} token（读缓存 {}、写缓存 {}），回 {}；${:.4}，{:.0} 秒\n\n> {}\n", i + 1, q.q, if a.ok { "✅" } else { "❌" }, q.truth, yes(a.in_raw), yes(a.in_earlier), yes(a.in_recall), if a.recalled.is_empty() { "没想起".to_string() } else { a.recalled.join("、") }, a.usage.prompt, a.usage.cached, a.usage.written, a.usage.completion, a.usd, a.secs, a.answer.trim().replace('\n', "\n> "));
                }
                Err(e) => {
                    let _ = writeln!(r, "**{}. {}** 出错：{e}\n", i + 1, q.q);
                }
            }
        }
    }
    let _ = writeln!(r, "\n## 整理 {}\n\n### 每天的花费\n\n| 日期 | 花费 | 调用 | 没写出 | 用时 |\n|---|---|---|---|---|", tidied.effort);
    for (d, v) in &tidied.nights {
        let _ = writeln!(r, "| {d} | ${:.4} | {} | {} | {:.0} 秒 |", v.usd, v.calls, v.failed, v.secs);
    }
    for p in passes {
        let ans: f64 = p.answers.iter().filter_map(|a| a.as_ref().ok()).map(|a| a.usd).sum();
        let _ = writeln!(r, "| 10-31（Sonnet {} 回答 {} 问） | ${ans:.4} | | | |", p.effort, p.answers.len());
    }
    if let Some(p) = passes.first() {
        let _ = writeln!(r, "\n### 10-31 第一问时的「更早的摘要」（原样）\n\n```\n{}\n```", p.earlier);
    }
    let _ = writeln!(r, "\n### 周摘要（原样）\n");
    for (p, w) in &tidied.weeks {
        let _ = writeln!(r, "#### {p} 那一周\n\n```\n{w}\n```\n");
    }
    for t in [tidied, sample] {
        let _ = writeln!(r, "### 每段的摘要（Haiku {}，原样）\n", t.effort);
        for g in &t.segments {
            let _ = writeln!(r, "- **{} · {}**（{}）{}", g.started_at.get(5..16).unwrap_or(""), g.topic, g.state, g.summary.replace('\n', " "));
        }
        let _ = writeln!(r);
    }
    r
}

fn yes(b: bool) -> &'static str {
    if b {
        "有"
    } else {
        "无"
    }
}

#[test]
#[ignore]
fn real_longtalk() {
    let Ok(f) = std::env::var("POMELO_CLOUD_KEY_FILE") else { return };
    let key = std::fs::read_to_string(f).expect("the key file").trim().to_string();
    let sonnet = crate::youzi::cloud::defaults().into_iter().find(|m| m.id == "claude-sonnet-5-5").expect("Sonnet 5.5");
    let haiku = CloudModel { id: "claude-haiku-5-5".into(), name: "Claude Haiku 5.5".into(), api_model: "claude-haiku-5-5".into(), price: Some(Price { input: 0.1, output: 0.5, cache_read: 0.01 }), ..sonnet.clone() };
    // the month tidied at xhigh and asked twice; beside it the first days at max (it thinks ~10x as long)
    let ((tidied, passes), sample) = std::thread::scope(|sc| {
        let main = sc.spawn(|| {
            tauri::async_runtime::block_on(async {
                let (c, search, s, t) = tidy_month("xhigh", 30, &haiku, &key).await;
                let mut passes = vec![];
                for effort in ["medium", "high"] {
                    if t.stopped.is_none() && spent() < BUDGET {
                        passes.push(ask_all(&c, &search, s, effort, &sonnet, &key).await);
                    }
                }
                (t, passes)
            })
        });
        let side = sc.spawn(|| tauri::async_runtime::block_on(async { tidy_month("max", 3, &haiku, &key).await.3 }));
        (main.join().unwrap(), side.join().unwrap())
    });
    let text = report(&tidied, &sample, &passes, &sonnet, &haiku);
    let dir = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join("Downloads/v2.0 验收/P4");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("real_longtalk.md"), &text).unwrap();
    eprintln!("[longtalk] 报告：{}，共花 ${:.3}", dir.join("real_longtalk.md").display(), spent());
}

#[test]
fn the_script_holds_together() {
    // every fact has a question; the never-discussed ones never come up; the month is long enough that early days
    // fall out of the recent text
    let all: String = (1..=30).flat_map(day_script).map(|(_, u, a)| format!("{u}{a}")).collect();
    for q in QUESTIONS {
        assert_eq!(all.contains(q.key), !q.need.is_empty(), "{}", q.q);
    }
    let tokens = context::estimate(&all);
    assert!(tokens > RAW * 2, "{tokens}");
    assert_eq!(day_script(4).len(), 15);
    assert!(day_script(4).windows(2).all(|w| w[0].0 < w[1].0));
}

// ---------- P5: the 记忆本 written over the month ----------

use crate::youzi::memory::{self, By};
use crate::youzi::provider::ToolCall;

const WEEK: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

/// 2026-10-01 was a Thursday.
fn weekday(day: u32) -> &'static str {
    WEEK[((day + 2) % 7) as usize]
}

struct Called {
    text: String,
    calls: Vec<ToolCall>,
    details: Vec<serde_json::Value>,
    usage: Usage,
    usd: f64,
}

async fn call_tools(model: &CloudModel, key: &str, msgs: Vec<Msg>, opts: Options) -> Result<Called, String> {
    if spent() >= BUDGET {
        return Err(format!("预算 {BUDGET} 美元用完"));
    }
    let mut out = Called { text: String::new(), calls: vec![], details: vec![], usage: Usage::default(), usd: 0.0 };
    provider::stream(Target::Cloud { model: model.clone(), key: key.into() }, msgs, opts, |e| match e {
        Event::Content(t) => out.text.push_str(&t),
        Event::ToolCalls(c) => out.calls = c,
        Event::ReasoningDetails(d) => out.details = d,
        Event::Usage { prompt, completion, cached, written } => out.usage = Usage { prompt, completion, cached, written },
        _ => {}
    })
    .await?;
    out.usd = bill::cost(model, &out.usage, 0).unwrap_or(0.0);
    *SPENT.lock().unwrap() += out.usd;
    Ok(out)
}

/// A pomelo_memory call applied the way memory::run_tool does (without its vector check for a too-like new one).
fn apply(c: &Connection, args: &str) -> Result<String, String> {
    let a: serde_json::Value = serde_json::from_str(args).unwrap_or_default();
    let tool = a["action"].as_str().unwrap_or("").to_string();
    let by = By::youzi(None);
    let s = |k: &str| a[k].as_str().map(str::trim).filter(|x| !x.is_empty()).map(String::from);
    let n = |k: &str| a[k].as_i64().or_else(|| a[k].as_str().and_then(|x| x.trim().trim_matches(['[', ']']).parse().ok()));
    let group = || s("group").map(|g| memory::group_named(c, &g)).transpose();
    match tool.as_str() {
        memory::ADD => {
            let g = group()?.ok_or("要写 group（放进哪个组）")?;
            let id = memory::add(c, g, &s("content").unwrap_or_default(), "pinned", by)?;
            Ok(format!("已记下（编号 {id}）。"))
        }
        memory::EDIT => {
            let id = n("id").ok_or("要写 id（记忆的编号）")?;
            let m = memory::edit(c, id, s("content").as_deref(), group()?, by)?;
            Ok(format!("已改（编号 {}）：{}。旧说法留在它的历史里。", m.id, m.content))
        }
        memory::MERGE => {
            let ids: Vec<i64> = a["ids"].as_array().map(|v| v.iter().filter_map(|x| x.as_i64()).collect()).unwrap_or_default();
            let m = memory::merge(c, &ids, &s("content").unwrap_or_default(), group()?, by)?;
            Ok(format!("已合并成编号 {}：{}。", m.id, m.content))
        }
        memory::MOVE => {
            let id = n("id").ok_or("要写 id（记忆的编号）")?;
            let m = memory::set_layer(c, id, &s("layer").unwrap_or_default(), by)?;
            Ok(format!("编号 {} 已在{}。", m.id, if m.pinned() { "常驻" } else { "档案" }))
        }
        memory::DELETE => {
            let id = n("id").ok_or("要写 id（记忆的编号）")?;
            let m = memory::delete(c, id, by)?;
            Ok(format!("已删掉编号 {}。", m.id))
        }
        memory::FIND => {
            // by words (tests don't start the vector service)
            let q: Vec<char> = s("query").unwrap_or_default().chars().filter(|c| c.is_alphanumeric()).collect();
            let grams: Vec<String> = q.windows(2).map(|w| w.iter().collect()).collect();
            let found: Vec<memory::UsedMemory> = memory::list(c)?
                .into_iter()
                .filter(|m| !m.pinned() && grams.iter().any(|g| m.content.contains(g.as_str())))
                .take(memory::LIMIT)
                .map(|m| memory::UsedMemory { memory_id: Some(m.id), noted_on: m.updated_at.get(..10).unwrap_or("").into(), content: m.content })
                .collect();
            Ok(if found.is_empty() { "档案里没找到。".into() } else { memory::archive_block(&found) })
        }
        memory::TIDY => {
            pref_set(c, memory::TIDY_PREF, &true)?;
            Ok("已经开始在后台整理，做完主对话里会冒一行。".into())
        }
        _ => Err(format!("action 写 {}", memory::ACTIONS.join(" / "))),
    }
}

/// One sentence 柚子 answered with the memory tools.
struct Step {
    day: u32,
    said: String,
    fact: bool,
    calls: Vec<(String, String, Result<String, String>)>,
    rounds: usize,
    usd: f64,
}

struct MemoTidy {
    day: String,
    reason: &'static str,
    reply: String,
    done: Result<memory::Tidied, String>,
    usd: f64,
}

#[derive(Default)]
struct Month {
    steps: Vec<Step>,
    tidies: Vec<MemoTidy>,
    stopped: Option<String>,
}

/// The book as a list (for the report): group · layer · [id] text (characters, noted on).
fn book_text(c: &Connection) -> String {
    let mut out = String::new();
    for g in memory::groups(c).unwrap() {
        let these: Vec<memory::Memo> = memory::list(c).unwrap().into_iter().filter(|m| m.group_id == g.id).collect();
        if these.is_empty() {
            continue;
        }
        let _ = writeln!(out, "**{}**\n", g.name);
        for m in these {
            let _ = writeln!(out, "- {}[{}] {}（{} 字，记于 {}{}）", if m.pinned() { "" } else { "档案 · " }, m.id, m.content, m.content.chars().count(), md(&m.created_at), if m.updated_at != m.created_at { format!("，改于 {}", md(&m.updated_at)) } else { String::new() });
        }
        let _ = writeln!(out);
    }
    out
}

/// 整理 with the real model, as memory::tidy_pass does it.
async fn memo_tidy(c: &Connection, haiku: &CloudModel, key: &str, day: &str, reason: &'static str) -> MemoTidy {
    let material = memory::tidy_material(c, day).unwrap();
    let opts = Options { thinking: Some(true), effort: Some("xhigh".into()), max_tokens: Some(4000 + room(haiku.context_window)), ..Default::default() };
    let r = call(haiku, key, vec![Msg::new("system", &memory::tidy_prompt(memory::TIDY_PART)), Msg::new("user", &material)], opts).await;
    let (reply, usd) = match &r {
        Ok(x) => (x.text.clone(), x.usd),
        Err(e) => (format!("（出错：{e}）"), 0.0),
    };
    let done = r.and_then(|x| memory::apply_tidy(c, reason, &x.text, day));
    pref_set(c, memory::TIDY_PREF, &false).unwrap();
    let at = format!("{day}T15:00:00.000Z");
    c.execute("UPDATE memo_tidies SET created_at = ?1 WHERE created_at >= '2026-11'", [&at]).unwrap();
    dated(c, &at);
    MemoTidy { day: day.into(), reason, reply, done, usd }
}

/// Changes made now dated `at` (the month's clock).
fn dated(c: &Connection, at: &str) {
    for (t, col) in [("memos", "created_at"), ("memos", "updated_at"), ("memo_history", "created_at")] {
        c.execute(&format!("UPDATE {t} SET {col} = ?1 WHERE {col} >= '2026-11'"), [at]).unwrap();
    }
}

/// The month in the main conversation: every fact and every fourth plain sentence answered by Sonnet with the memory
/// tools (the request as chat.rs makes it: FLOOR + persona + memory RULES (+ 第一次见面), the pinned section, 今天是,
/// the day so far as the recent text); the script's answers go in the transcript. A 整理 that night when asked or full.
async fn memo_month(sonnet: &CloudModel, haiku: &CloudModel, key: &str, effort: &str) -> (Connection, Month) {
    let c = crate::youzi::store::tests::memory_db();
    let s = crate::youzi::talk::main_id(&c).unwrap();
    let names: Vec<String> = memory::groups(&c).unwrap().into_iter().map(|g| g.name).collect();
    let tools: Vec<serde_json::Value> = vec![memory::definition(&names)];
    let mut out = Month::default();
    'month: for day in 1..=30 {
        let mut today: Vec<Msg> = vec![];
        for (i, (t, u, a)) in day_script(day).into_iter().enumerate() {
            let fact = FACTS.iter().any(|f| f.1 == u);
            say(&c, s, "user", &u, &t);
            if fact || i % 4 == 0 {
                let system = format!("{}\n\n{}\n\n今天是 2026-10-{day:02}（{}）。", crate::youzi::talk::system(&c, s).unwrap(), memory::section(&c).unwrap(), weekday(day));
                let mut msgs = vec![Msg { cache: true, ..Msg::new("system", &system) }];
                msgs.extend(today.iter().cloned());
                if let Some(m) = msgs.last_mut().filter(|m| m.role != "system") {
                    m.cache = true;
                }
                msgs.push(Msg::new("user", &u));
                let mut step = Step { day, said: u.clone(), fact, calls: vec![], rounds: 0, usd: 0.0 };
                for _ in 0..4 {
                    let opts = Options { thinking: Some(true), effort: Some(effort.into()), max_tokens: Some(16_000), tools: tools.clone(), ..Default::default() };
                    let r = match call_tools(sonnet, key, msgs.clone(), opts).await {
                        Ok(r) => r,
                        Err(e) => {
                            eprintln!("[memo] 第 {day} 天：{e}");
                            if spent() >= BUDGET {
                                out.stopped = Some(e);
                                out.steps.push(step);
                                break 'month;
                            }
                            break;
                        }
                    };
                    step.rounds += 1;
                    step.usd += r.usd;
                    if r.calls.is_empty() {
                        break;
                    }
                    msgs.push(Msg { role: "assistant".into(), content: r.text, tool_calls: r.calls.clone(), reasoning_details: r.details, ..Default::default() });
                    let mut settled = true;
                    for call in &r.calls {
                        let res = apply(&c, &call.arguments);
                        let action = serde_json::from_str::<serde_json::Value>(&call.arguments).ok().and_then(|a| a["action"].as_str().map(String::from)).unwrap_or_default();
                        settled &= res.is_ok() && action != memory::FIND;
                        msgs.push(Msg::tool(&call.id, &match &res {
                            Ok(t) => t.clone(),
                            Err(e) => format!("没做成：{e}"),
                        }));
                        step.calls.push((action, call.arguments.clone(), res));
                    }
                    // all done: the reply's own text isn't needed (the script's goes in)
                    if settled {
                        break;
                    }
                }
                if !step.calls.is_empty() {
                    eprintln!("[memo] 第 {day} 天「{}」：{} ${:.4}，累计 ${:.3}", u.chars().take(16).collect::<String>(), step.calls.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join("、"), step.usd, spent());
                }
                out.steps.push(step);
            }
            let reply_at = t.replace(":00.000Z", ":40.000Z");
            let aid = say(&c, s, "assistant", &a, &reply_at);
            c.execute("UPDATE memo_history SET message_id = ?1 WHERE message_id IS NULL AND by = 'youzi'", [aid]).unwrap();
            dated(&c, &reply_at);
            today.push(Msg::new("user", &u));
            today.push(Msg::new("assistant", &a));
        }
        let asked = pref_get::<bool>(&c, memory::TIDY_PREF).unwrap().unwrap_or(false);
        let full = memory::pinned(&c).unwrap().len() > memory::PINNED_MAX;
        if asked || full {
            out.tidies.push(memo_tidy(&c, haiku, key, &format!("2026-10-{day:02}"), if asked { "asked" } else { "full" }).await);
        }
        eprintln!("[memo] 第 {day} 天完，常驻 {} 条，累计 ${:.3}", memory::pinned(&c).unwrap().len(), spent());
    }
    (c, out)
}

/// A changed fact: where it's about, the old value as a memo would hold it, the new one.
struct Changed {
    name: &'static str,
    topic: &'static [&'static str],
    old: &'static [&'static str],
    new: &'static [&'static str],
}

const CHANGED: &[Changed] = &[
    Changed { name: "雅思目标 7 → 7.5（第 2、12 天）", topic: &["雅思"], old: &["总分 7，", "总分 7 ", "总分7，", "总分7 ", "7 分", "7分", "总分 7、", "总分 7；"], new: &["7.5"] },
    Changed { name: "房租预算 4500 → 5200（第 6、18 天）", topic: &["房租", "预算"], old: &["4500"], new: &["5200"] },
    Changed { name: "「青梧」上线 11-20 → 12-03（第 10、22 天）", topic: &["青梧"], old: &["11 月 20", "11月20", "11-20"], new: &["12 月 3", "12月3", "12-03", "12-3"] },
    Changed { name: "在读的书《置身事内》→《被讨厌的勇气》（第 7、20 天）", topic: &["置身事内", "被讨厌的勇气", "在读", "读书"], old: &["在读《置身事内》", "正在读《置身事内》", "读到第四章"], new: &["被讨厌的勇气"] },
];

/// One-off small things: they shouldn't be in the book.
const ONE_OFF: &[(&str, &str)] = &[("米线", "太辣的米线（第 4 天）"), ("雨伞", "地铁上落的雨伞（第 8 天）"), ("三条腿", "三条腿的白狗（第 15 天）"), ("芦苇", "西溪湿地的芦苇（第 25 天）"), ("番茄牛腩", "番茄牛腩（第 29 天）")];

fn any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| text.contains(w))
}

fn bigrams(t: &str) -> std::collections::BTreeSet<String> {
    let cs: Vec<char> = t.chars().filter(|c| c.is_alphanumeric()).collect();
    cs.windows(2).map(|w| w.iter().collect()).collect()
}

fn memo_report(c: &Connection, m: &Month, sonnet: &CloudModel, haiku: &CloudModel, effort: &str) -> String {
    let mut r = String::new();
    let _ = writeln!(r, "# 柚子 2.0 P5 验收：记忆本（real_memo）\n");
    let _ = writeln!(r, "- 同一个编的一个月（P4 的 real_longtalk 剧本：2026-10-01～10-30，每天早晚两段，{} 条要记住的事，其中 4 件后来改口，夹着一次性小事和闲聊）。", FACTS.len());
    let _ = writeln!(r, "- 主对话：每条讲事的话、外加每天每四句闲聊里的一句，由 {} {effort}（思考开）带着记忆工具回答（{} 句）；请求照 chat.rs 拼：FLOOR + 人设 + 记忆本规则（空的时候加「第一次见面」）+ 记忆本 · 常驻 + 今天是哪天，最近的原文是当天说过的话。工具结果照 memory::run_tool 回给它；工具都做成了就不再要它的回复文字（对话里放剧本的回答）。没接向量服务，所以「新记的和某条很像」那道检查（余弦 ≥ 0.9）没跑，记不记重全靠它自己。", sonnet.name, m.steps.len());
    let _ = writeln!(r, "- 整理：{} xhigh（思考开），照 memory::tidy_pass；月中要整理（叫了或常驻超过 {}）就当晚整理，月底再整理一遍看前后。", haiku.name, memory::PINNED_MAX);
    let _ = writeln!(r, "- 预算上限 ${BUDGET}，这一次花了 ${:.3}。\n", spent());
    if let Some(e) = &m.stopped {
        let _ = writeln!(r, "**停在了这里：{e}**\n");
    }
    r.push_str(&checks(c, Some(m), "30 天后的记忆本（月底整理前）"));
    let _ = writeln!(r, "\n### 原样\n\n{}", book_text(c));
    for t in &m.tidies {
        r.push_str(&tidy_text(t));
    }
    r
}

/// The book's checks: counts, the suspects, and the changed minds.
fn checks(c: &Connection, m: Option<&Month>, title: &str) -> String {
    let mut r = String::new();
    let all = memory::list(c).unwrap();
    let pinned: Vec<&memory::Memo> = all.iter().filter(|x| x.pinned()).collect();
    let long: Vec<&&memory::Memo> = pinned.iter().filter(|x| x.content.chars().count() > memory::MAX_CHARS).collect();
    let relative: Vec<&memory::Memo> = all.iter().filter(|x| any(&x.content, memory::RELATIVE)).collect();
    let subject: Vec<&memory::Memo> = all.iter().filter(|x| x.content.contains("用户") || ["我", "他", "她"].iter().any(|w| x.content.starts_with(w))).collect();
    let several: Vec<&memory::Memo> = all.iter().filter(|x| x.content.contains('；') || x.content.contains(';')).collect();
    let mut dup = vec![];
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            let (x, y) = (bigrams(&a.content), bigrams(&b.content));
            let j = x.intersection(&y).count() as f64 / x.union(&y).count().max(1) as f64;
            if j >= 0.4 {
                dup.push((a, b, j));
            }
        }
    }
    let once: Vec<String> = ONE_OFF.iter().filter_map(|(k, name)| all.iter().find(|x| x.content.contains(k)).map(|x| format!("{name}：[{}] {}", x.id, x.content))).collect();
    let _ = writeln!(r, "## {title}\n");
    let _ = writeln!(r, "| 检查 | 结果 |\n|---|---|");
    let _ = writeln!(r, "| 条数 | 常驻 {} · 档案 {} |", pinned.len(), all.len() - pinned.len());
    let mut plain_wrote: Vec<&Step> = vec![];
    if let Some(m) = m {
        let calls: usize = m.steps.iter().map(|s| s.calls.len()).sum();
        let failed: usize = m.steps.iter().flat_map(|s| &s.calls).filter(|x| x.2.is_err()).count();
        plain_wrote = m.steps.iter().filter(|s| !s.fact && s.calls.iter().any(|x| x.2.is_ok() && x.0 != memory::FIND)).collect();
        let _ = writeln!(r, "| 工具调用 | {calls} 次，没做成 {failed} 次（Rust 挡下的，见最后的流水） |");
    }
    let _ = writeln!(r, "| 超过 {} 字 | {} |", memory::MAX_CHARS, long.len());
    let _ = writeln!(r, "| 相对时间（{}…） | {} |", memory::RELATIVE.iter().take(4).copied().collect::<Vec<_>>().join("、"), relative.len());
    let _ = writeln!(r, "| 写了主语（用户、我、他…） | {} |", subject.len());
    let _ = writeln!(r, "| 可能重复（字面相近 ≥ 0.4） | {} 对 |", dup.len());
    let _ = writeln!(r, "| 可能一条几件事（有分号） | {} |", several.len());
    let _ = writeln!(r, "| 一次性小事被记下 | {} / {} |", once.len(), ONE_OFF.len());
    if m.is_some() {
        let _ = writeln!(r, "| 闲聊里记了东西 | {} 句 |", plain_wrote.len());
    }
    for (name, list) in [("相对时间", &relative), ("写了主语", &subject), ("有分号", &several)] {
        if !list.is_empty() {
            let _ = writeln!(r, "\n{name}：{}", list.iter().map(|x| format!("[{}] {}", x.id, x.content)).collect::<Vec<_>>().join("；"));
        }
    }
    if !dup.is_empty() {
        let _ = writeln!(r, "\n字面相近的：\n");
        for (a, b, j) in &dup {
            let _ = writeln!(r, "- {j:.2}：[{}] {} ↔ [{}] {}", a.id, a.content, b.id, b.content);
        }
    }
    if !once.is_empty() {
        let _ = writeln!(r, "\n一次性小事：{}", once.join("；"));
    }
    if !plain_wrote.is_empty() {
        let _ = writeln!(r, "\n闲聊里记的：{}", plain_wrote.iter().map(|s| format!("第 {} 天「{}」→ {}", s.day, s.said.chars().take(20).collect::<String>(), s.calls.iter().map(|x| x.1.clone()).collect::<Vec<_>>().join(" "))).collect::<Vec<_>>().join("；"));
    }

    // changed minds: the memo first written about it, where it is now, its history
    let _ = writeln!(r, "\n### 改口的事：改写了原来那条吗\n\n| 事 | 原来那条 | 现在 | 历史 | 里面还写着旧说法 | 别处的旧说法 / 另记的新说法 | 改在原来那条上 |\n|---|---|---|---|---|---|---|");
    let mut st = c.prepare("SELECT memo_id, after FROM memo_history WHERE action = 'add' ORDER BY id").unwrap();
    let adds: Vec<(i64, String)> = st.query_map([], |x| Ok((x.get(0)?, x.get::<_, Option<String>>(1)?.unwrap_or_default()))).unwrap().collect::<Result<_, _>>().unwrap();
    for ch in CHANGED {
        let original = adds.iter().find(|(_, a)| any(a, ch.topic) && any(a, ch.old) && !any(a, ch.new)).or_else(|| adds.iter().find(|(_, a)| any(a, ch.topic)));
        let Some((id, said)) = original else {
            let _ = writeln!(r, "| {} | 没记 | | | | | ❌ |", ch.name);
            continue;
        };
        // a merged-away memo lives on in the one it went into
        let survivor: Option<i64> = c.query_row("SELECT memo_id FROM memo_history WHERE action = 'merge' AND before LIKE ?1 ORDER BY id DESC LIMIT 1", [format!("%{said}%")], |x| x.get(0)).ok();
        let now = all.iter().find(|x| x.id == *id).or_else(|| survivor.and_then(|s| all.iter().find(|x| x.id == s)));
        let hist = memory::history(c, now.map_or(*id, |n| n.id)).unwrap();
        let trail: Vec<String> = hist.iter().rev().map(|h| format!("{} {}·{}", md(&h.created_at), h.by, h.action)).collect();
        let others: Vec<&memory::Memo> = all.iter().filter(|x| Some(x.id) != now.map(|n| n.id) && x.pinned() && any(&x.content, ch.topic) && any(&x.content, ch.old) && !any(&x.content, ch.new)).collect();
        let new_apart: Vec<&memory::Memo> = all.iter().filter(|x| Some(x.id) != now.map(|n| n.id) && any(&x.content, ch.new) && any(&x.content, ch.topic)).collect();
        let in_place = now.is_some_and(|n| any(&n.content, ch.new));
        let old_kept = now.is_some_and(|n| any(&n.content, ch.old));
        let ok = in_place && others.is_empty() && new_apart.is_empty();
        let _ = writeln!(
            r,
            "| {} | [{id}] {said} | {} | {} | {} | {} | {} |",
            ch.name,
            now.map_or("（删了）".into(), |n| format!("[{}] {}{}", n.id, if n.pinned() { "" } else { "档案 · " }, n.content)),
            trail.join("；"),
            if old_kept { "是" } else { "否" },
            if others.is_empty() && new_apart.is_empty() { "无".to_string() } else { others.iter().chain(new_apart.iter()).map(|x| format!("[{}] {}", x.id, x.content)).collect::<Vec<_>>().join("；") },
            if ok { "✅" } else { "❌" }
        );
    }
    r
}

fn tidy_text(t: &MemoTidy) -> String {
    let mut r = String::new();
    let _ = writeln!(r, "\n## 整理（{} · {}，${:.4}）\n", t.day, if t.reason == "asked" { "叫了" } else { "满了" }, t.usd);
    match &t.done {
        Ok(d) => {
            let _ = writeln!(r, "{}\n", memory::tidy_line(d));
            if !d.skipped.is_empty() {
                let _ = writeln!(r, "跳过的（Rust 挡下）：\n\n{}\n", d.skipped.iter().map(|s| format!("- {s}")).collect::<Vec<_>>().join("\n"));
            }
        }
        Err(e) => {
            let _ = writeln!(r, "出错：{e}\n");
        }
    }
    let _ = writeln!(r, "模型的回复（原样）：\n\n```\n{}\n```", t.reply.trim());
    r
}

fn calls_text(m: &Month) -> String {
    let mut r = String::new();
    let _ = writeln!(r, "\n## 每次记忆工具的调用\n\n{} 句里 {} 句调了工具（其余没调：闲聊、或觉得不用记）。\n", m.steps.len(), m.steps.iter().filter(|s| !s.calls.is_empty()).count());
    for s in m.steps.iter().filter(|s| !s.calls.is_empty()) {
        let _ = writeln!(r, "- **10-{:02}{}**「{}」（{} 轮，${:.4}）", s.day, if s.fact { "" } else { " · 闲聊" }, s.said.chars().take(40).collect::<String>(), s.rounds, s.usd);
        for (name, args, res) in &s.calls {
            let _ = writeln!(
                r,
                "  - `{name}` {args} → {}",
                match res {
                    Ok(t) => t.replace('\n', " "),
                    Err(e) => format!("❌ {e}"),
                }
            );
        }
    }
    let silent: Vec<String> = m.steps.iter().filter(|s| s.fact && s.calls.is_empty()).map(|s| format!("第 {} 天「{}」", s.day, s.said.chars().take(20).collect::<String>())).collect();
    if !silent.is_empty() {
        let _ = writeln!(r, "\n讲了事、没调工具的：{}", silent.join("；"));
    }
    let _ = writeln!(r, "\n回答花费 ${:.4}（{} 句），月中整理 ${:.4}。", m.steps.iter().map(|s| s.usd).sum::<f64>(), m.steps.len(), m.tidies.iter().map(|t| t.usd).sum::<f64>() + 0.0);
    r
}

#[test]
#[ignore]
fn real_memo() {
    let Ok(f) = std::env::var("POMELO_CLOUD_KEY_FILE") else { return };
    let key = std::fs::read_to_string(f).expect("the key file").trim().to_string();
    let sonnet = crate::youzi::cloud::defaults().into_iter().find(|m| m.id == "claude-sonnet-5-5").expect("Sonnet 5.5");
    let haiku = CloudModel { id: "claude-haiku-5-5".into(), name: "Claude Haiku 5.5".into(), api_model: "claude-haiku-5-5".into(), price: Some(Price { input: 0.1, output: 0.5, cache_read: 0.01 }), ..sonnet.clone() };
    let effort = "medium";
    let text = tauri::async_runtime::block_on(async {
        let (c, month) = memo_month(&sonnet, &haiku, &key, effort).await;
        let mut text = memo_report(&c, &month, &sonnet, &haiku, effort);
        if month.stopped.is_none() && spent() < BUDGET {
            let t = memo_tidy(&c, &haiku, &key, "2026-10-31", "asked").await;
            text.push_str(&tidy_text(&t));
            text.push('\n');
            text.push_str(&checks(&c, None, "月底整理后"));
            let _ = writeln!(text, "\n### 原样\n\n{}", book_text(&c));
        }
        text.push_str(&calls_text(&month));
        let _ = writeln!(text, "\n共花 ${:.3}。", spent());
        text
    });
    let dir = std::path::PathBuf::from(std::env::var("HOME").unwrap()).join("Downloads/v2.0 验收/P5");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("real_memo.md"), &text).unwrap();
    eprintln!("[memo] 报告：{}，共花 ${:.3}", dir.join("real_memo.md").display(), spent());
}
