enum SceneLabelNames {
    static let japanese: [String: [String]] = Dictionary(
        uniqueKeysWithValues: entries.split(whereSeparator: \.isWhitespace).map { entry in
            let halves = entry.split(separator: "=")
            return (String(halves[0]), halves[1].split(separator: ",").map(String.init))
        }
    )

    private static let entries = """
    abacus=そろばん accordion=アコーディオン acorn=どんぐり acrobat=アクロバット,曲芸 adult=大人 adult_cat=成猫,猫 agriculture=農業
    aircraft=航空機 airplane=飛行機 airport=空港 airshow=航空ショー alley=路地 alligator_crocodile=ワニ almond=アーモンド
    ambulance=救急車 amusement_park=遊園地 anchovy=アンチョビ angelfish=エンゼルフィッシュ animal=動物 ant=アリ antipasti=前菜
    anvil=金床 apartment=アパート,マンション apple=りんご appliance=家電 apricot=あんず apron=エプロン aquarium=水族館,水槽 arachnid=クモ類
    arch=アーチ archery=アーチェリー,弓道 arena=アリーナ armchair=肘掛け椅子 art=アート,芸術 arthropods=節足動物 artichoke=アーティチョーク
    arugula=ルッコラ asparagus=アスパラガス athletics=陸上競技 atm=ATM,現金自動預払機 atv=バギー auditorium=講堂,ホール aurora=オーロラ
    australian_shepherd=オーストラリアンシェパード automobile=自動車,車 avocado=アボカド axe=斧 baby=赤ちゃん backgammon=バックギャモン
    backhoe=ショベルカー backpack=リュック,バックパック bacon=ベーコン badminton=バドミントン bag=バッグ,かばん bagel=ベーグル
    baked_goods=焼き菓子,パン baklava=バクラヴァ balcony=バルコニー,ベランダ ball=ボール ballet=バレエ ballet_dancer=バレリーナ,バレエ
    ballgames=球技 balloon=風船 balloon_hotair=熱気球,気球 banana=バナナ banner=横断幕,バナー bar=バー barbell=バーベル barge=はしけ
    barn=納屋 barnacle=フジツボ barracuda=バラクーダ barrel=樽 baseball=野球 baseball_bat=野球バット baseball_hat=野球帽
    basenji=バセンジー basket_container=かご,バスケット basketball=バスケットボール basset=バセットハウンド bath=入浴,風呂 bathrobe=バスローブ
    bathroom=浴室,洗面所 bathroom_faucet=浴室の蛇口 bathroom_room=浴室,洗面所 beach=ビーチ,海岸,砂浜 beagle=ビーグル bean=豆
    beanie=ニット帽 bear=クマ bed=ベッド bedding=寝具,布団 bedroom=寝室 bee=ハチ beef=牛肉 beehive=ハチの巣 beekeeping=養蜂 beer=ビール
    beet=ビーツ begonia=ベゴニア bell=鐘,ベル bell_pepper=パプリカ,ピーマン belltower=鐘楼 bellydance=ベリーダンス bench=ベンチ
    bernese_mountain=バーニーズマウンテンドッグ berry=ベリー bib=よだれかけ bichon=ビションフリーゼ bicycle=自転車 billboards=看板,屋外広告
    billiards=ビリヤード binoculars=双眼鏡 bird=鳥 birdhouse=巣箱 birthday_cake=誕生日ケーキ,バースデーケーキ biryani=ビリヤニ
    biscotti=ビスコッティ biscuit=ビスケット bison=バイソン blackberry=ブラックベリー bleachers=観客席 blender=ミキサー blizzard=吹雪
    blocks=ブロック,積み木 blossom=花 blue_sky=青空 blueberry=ブルーベリー boar=イノシシ board_game=ボードゲーム boat=ボート,船
    boathouse=艇庫 bobcat=ボブキャット bodyboard=ボディボード bongo_drum=ボンゴ bonsai=盆栽 book=本 bookshelf=本棚 boot=ブーツ
    bottle=ボトル,瓶 bouquet=花束,ブーケ bowl=ボウル,椀 bowling=ボウリング bowtie=蝶ネクタイ boxing=ボクシング branch=枝 brass_music=金管楽器
    bread=パン breakdancing=ブレイクダンス brick=レンガ brick_oven=石窯 bride=花嫁 bridesmaid=ブライズメイド bridge=橋
    briefcase=ブリーフケース broccoli=ブロッコリー broom=ほうき brownie=ブラウニー bruschetta=ブルスケッタ bubble_tea=タピオカティー
    bucket=バケツ building=建物,ビル bulldog=ブルドッグ bulldozer=ブルドーザー bullfighting=闘牛 bungee=バンジージャンプ burrito=ブリトー
    bus=バス butter=バター butterfly=蝶 cabinet=戸棚,キャビネット cableway=ロープウェイ cactus=サボテン cage=檻,ケージ cake=ケーキ
    cake_regular=ケーキ cakestand=ケーキスタンド calculator=電卓 calendar=カレンダー caliper=ノギス camel=ラクダ camera=カメラ
    camping=キャンプ candle=ろうそく,キャンドル candlestick=燭台 candy=キャンディー,飴 candy_cane=キャンディケイン candy_other=キャンディー,飴
    canine=イヌ科 canoe=カヌー cantaloupe=メロン canyon=峡谷 caprese=カプレーゼ car=車,自動車 car_seat=チャイルドシート caramel=キャラメル
    cardboard_box=段ボール箱 carnation=カーネーション carnival=カーニバル carousel=メリーゴーランド carrot=にんじん cart=カート carton=紙パック
    cashew=カシューナッツ casino=カジノ casserole=キャセロール cassette=カセットテープ castle=城 cat=猫 caterpillar=イモムシ,毛虫
    cauliflower=カリフラワー cave=洞窟 cd=CD celebration=お祝い celery=セロリ celestial_body=天体 celestial_body_other=天体
    cellar=地下貯蔵庫 cello=チェロ centipede=ムカデ cephalopod=頭足類,イカ,タコ cereal=シリアル ceremony=式典,儀式 cetacean=クジラ,イルカ
    chainsaw=チェーンソー chair=椅子 chair_other=椅子 chairlift=リフト chaise=寝椅子 chalkboard=黒板 chameleon=カメレオン
    chandelier=シャンデリア chart=グラフ,図表 checkbook=小切手帳 cheerleading=チアリーディング cheese=チーズ cheesecake=チーズケーキ
    cheetah=チーター cherry=さくらんぼ chess=チェス chestnut=栗 chewing_gum=ガム chihuahua=チワワ child=子ども chimney=煙突
    chinchilla=チンチラ chives=チャイブ chocolate=チョコレート chocolate_chip=チョコチップ chopsticks=箸
    christmas_decoration=クリスマス飾り,クリスマス christmas_tree=クリスマスツリー,クリスマス chrysanthemum=菊 cigar=葉巻 cigarette=たばこ
    cilantro=パクチー circuit_board=基板 circus=サーカス citrus_fruit=柑橘類 cityscape=街並み,都市 clam=二枚貝 clarinet=クラリネット
    classroom=教室 cliff=崖 cloak=マント clock=時計 clock_tower=時計塔 closet=クローゼット clothesline=物干し clothespin=洗濯ばさみ
    clothing=服,衣類 cloudy=曇り,雲 clover=クローバー clown=ピエロ clownfish=カクレクマノミ cockatoo=オウム cocktail=カクテル
    coconut=ココナッツ coffee=コーヒー coffee_bean=コーヒー豆 coin=硬貨,コイン coleslaw=コールスロー collie=コリー compass=方位磁針,コンパス
    computer=コンピューター,パソコン computer_keyboard=キーボード computer_monitor=モニター computer_mouse=マウス
    computer_tower=デスクトップパソコン concert=コンサート,ライブ conch=巻貝 condiment=調味料 conference=会議
    consumer_electronics=電子機器 container=容器 convertible=オープンカー conveyance=乗り物 cookie=クッキー cookware=調理器具
    coral_reef=サンゴ礁 cord=コード,ひも corgi=コーギー corkscrew=栓抜き corn=とうもろこし cornflower=ヤグルマギク cosmetic_tool=化粧道具
    costume=衣装,仮装 cougar=ピューマ coupon=クーポン cow=牛 cowboy_hat=カウボーイハット coyote_wolf=オオカミ,コヨーテ crab=カニ
    cranberry=クランベリー crane_construction=クレーン crate=木箱 credit_card=クレジットカード creek=小川 crepe=クレープ crib=ベビーベッド
    cricket_sport=クリケット croissant=クロワッサン crosswalk=横断歩道 crowd=人混み,群衆 cruise_ship=クルーズ船 crutch=松葉杖
    cubicle=オフィスの個室ブース cucumber=きゅうり cup=カップ cupcake=カップケーキ currency=通貨,お金 curry=カレー curtain=カーテン
    cutting_board=まな板 cycling=サイクリング dachshund=ダックスフント daffodil=スイセン dahlia=ダリア daikon=大根 daisy=デイジー
    dalmatian=ダルメシアン dam=ダム dancing=ダンス dandelion=タンポポ dartboard=ダーツ dashboard=ダッシュボード daytime=昼間
    decanter=デカンタ deck=デッキ decoration=飾り decorative_plant=観葉植物 deejay=DJ deer=鹿 desert=砂漠 desk=机
    dessert=デザート,スイーツ diagram=図解,図 dial=文字盤,ダイヤル diaper=おむつ dice=サイコロ dill=ディル dining_room=ダイニング,食堂
    dinosaur=恐竜 diorama=ジオラマ dirt_road=未舗装路 disco_ball=ミラーボール dishwasher=食器洗い機 diskette=フロッピーディスク
    diving=ダイビング doberman=ドーベルマン dock=桟橋,ドック document=書類,文書 dog=犬 doll=人形 dolphin=イルカ dome=ドーム domicile=住宅
    domino=ドミノ donkey=ロバ donut=ドーナツ door=ドア,扉 dove=ハト dragon_parade=龍舞 dragonfly=トンボ dressage=馬場馬術 drink=飲み物
    drinking_glass=グラス,コップ driveway=私道 drone_machine=ドローン drum=ドラム,太鼓 dumbbell=ダンベル dumpling=餃子,点心
    durian=ドリアン eagle=ワシ earmuffs=耳当て easel=イーゼル easter_egg=イースターエッグ edamame=枝豆 egg=卵 eggplant=なす
    electric_fan=扇風機 elephant=ゾウ elevator=エレベーター elk=ヘラジカ embers=残り火 engine_vehicle=エンジン
    entertainer=芸人,パフォーマー envelope=封筒 equestrian=乗馬,馬術 escalator=エスカレーター eucalyptus_tree=ユーカリ evergreen=常緑樹
    extinguisher=消火器 eyeglasses=メガネ fairground=移動遊園地 falafel=ファラフェル farm=農場 fedora=中折れ帽 feline=ネコ科
    fence=柵,フェンス fencing_sport=フェンシング ferns=シダ ferret=フェレット ferris_wheel=観覧車 fig=いちじく figurine=フィギュア,置物
    fire=火,炎 firecracker=爆竹 fireplace=暖炉 firetruck=消防車 fireworks=花火 fish=魚 fishbowl=金魚鉢 fishing=釣り
    fishtank=水槽 flag=旗 flagpole=旗竿 flame=炎 flamingo=フラミンゴ flan=プリン flashlight=懐中電灯 flipchart=フリップチャート
    flower=花 flower_arrangement=生け花,フラワーアレンジメント flute=フルート folding_chair=折りたたみ椅子 foliage=葉,草木 fondue=フォンデュ
    food=食べ物,料理 foosball=テーブルサッカー football=アメリカンフットボール footwear=靴,履物 forest=森 fork=フォーク forklift=フォークリフト
    formula_one_car=F1,レーシングカー fountain=噴水 fox=キツネ frame=額縁 fried_chicken=フライドチキン,唐揚げ fried_egg=目玉焼き
    fries=フライドポテト frisbee=フリスビー frog=カエル frozen_dessert=冷菓 fruit=果物,フルーツ fruitcake=フルーツケーキ furniture=家具
    gamepad=ゲームコントローラー games=ゲーム garage=ガレージ,車庫 garden=庭,庭園 gargoyle=ガーゴイル garlic=にんにく gas_mask=ガスマスク
    gastropod=巻貝,カタツムリ gazebo=あずまや gears=歯車 gecko=ヤモリ gerbil=スナネズミ german_shepherd=ジャーマンシェパード geyser=間欠泉
    gift=プレゼント,贈り物 gift_card=ギフトカード gingerbread=ジンジャーブレッド giraffe=キリン glacier=氷河 glove=手袋 glove_other=手袋
    go_kart=ゴーカート goat=ヤギ goggles=ゴーグル goldfish=金魚 golf=ゴルフ golf_ball=ゴルフボール golf_club=ゴルフクラブ
    golf_course=ゴルフ場 gown=ガウン graduation=卒業式,卒業 graffiti=落書き grain=穀物 grand_prix=グランプリ,カーレース grape=ぶどう
    grapefruit=グレープフルーツ grass=草,芝生 grater=おろし金 grave=墓 green_beans=さやいんげん greenhouse=温室 greyhound=グレイハウンド
    grill=グリル grilled_chicken=グリルチキン,焼き鳥 groom=花婿 guacamole=ワカモレ guava=グアバ guitar=ギター gull=カモメ guppy=グッピー
    gymnastics=体操 gyoza=餃子 habanero=ハバネロ ham=ハム hamburger=ハンバーガー hammer=ハンマー,金づち hammock=ハンモック hamster=ハムスター
    handwriting=手書き hangar=格納庫 hangglider=ハンググライダー harbour=港 hardhat=ヘルメット harp=ハープ hat=帽子 haze=もや,霞
    headgear=かぶり物 headphones=ヘッドホン health_club=ジム,スポーツクラブ hedgehog=ハリネズミ helicopter=ヘリコプター helmet=ヘルメット
    henna=ヘナ herb=ハーブ heron=サギ high_chair=子ども用椅子 high_heel=ハイヒール hiking=ハイキング,登山 hill=丘 hippopotamus=カバ
    hockey=ホッケー holly=ヒイラギ honey=はちみつ honeydew=メロン hoodie=パーカー hookah=水たばこ horse=馬 horseshoe=蹄鉄 hospital=病院
    hotdog=ホットドッグ hound=猟犬 hourglass=砂時計 house_single=一軒家,家 houseboat=ハウスボート housewares=家庭用品 hula=フラダンス
    hummingbird=ハチドリ hummus=フムス hunting=狩猟 hurdle=ハードル husky=ハスキー hydrant=消火栓 hyena=ハイエナ ice=氷
    ice_cream=アイスクリーム ice_skates=スケート靴 ice_skating=アイススケート iceberg=氷山 igloo=イグルー,かまくら iguana=イグアナ
    illustrations=イラスト insect=昆虫,虫 interior_room=室内,部屋 interior_shop=店内 irish_wolfhound=アイリッシュウルフハウンド
    iron_clothing=アイロン island=島 ivy=ツタ jack_o_lantern=ジャックオーランタン,ハロウィン jack_russell_terrier=ジャックラッセルテリア
    jacket=ジャケット,上着 jacuzzi=ジャグジー jalapeno=ハラペーニョ jar=瓶,壺 jeans=ジーンズ jeep=ジープ jello=ゼリー jelly=ジャム,ゼリー
    jellyfish=クラゲ jetski=水上バイク jewelry=ジュエリー,アクセサリー jigsaw=ジグソーパズル jockey_horse=騎手,競馬 joystick=ジョイスティック
    jug=水差し juggling=ジャグリング juice=ジュース juicer=ジューサー jungle=ジャングル kangaroo=カンガルー karaoke=カラオケ kayak=カヤック
    kebab=ケバブ keg=ビア樽 kettle=やかん keypad=テンキー kickboxing=キックボクシング kilt=キルト kimono=着物 kitchen=キッチン,台所
    kitchen_countertop=調理台 kitchen_faucet=台所の蛇口 kitchen_oven=オーブン kitchen_room=キッチン,台所 kitchen_sink=流し台
    kite=凧 kiteboarding=カイトボード kitten=子猫,猫 kiwi=キウイ knife=ナイフ,包丁 koala=コアラ kohlrabi=コールラビ koi=鯉 lab_coat=白衣
    ladle=おたま ladybug=てんとう虫 lake=湖 lamp=ランプ,照明 lamppost=街灯 land=陸地 lantern=ランタン,提灯 laptop=ノートパソコン
    laundry_machine=洗濯機 lava=溶岩 leash=リード leek=長ねぎ,リーキ lemon=レモン lemongrass=レモングラス lemur=キツネザル leopard=ヒョウ
    leotard=レオタード lettuce=レタス library=図書館 license_plate=ナンバープレート lifejacket=ライフジャケット lifesaver=浮き輪
    light=光,照明 light_bulb=電球 lighter=ライター lighthouse=灯台 lightning=稲妻,雷 lily=ユリ lime=ライム limousine=リムジン
    lion=ライオン lionfish=ミノカサゴ liquid=液体 liquor=酒,蒸留酒 living_room=リビング,居間 lizard=トカゲ llama=ラマ loafer=ローファー
    lobster=ロブスター lollipop=棒付きキャンディー luggage=荷物,旅行かばん lychee=ライチ lynx=オオヤマネコ macadamia=マカダミアナッツ machine=機械
    mackerel=サバ magazine=雑誌 mailbox=郵便受け,ポスト malamute=マラミュート malinois=マリノア mallet=木槌 mammal=哺乳類
    mandarine=みかん mango=マンゴー mangosteen=マンゴスチン mangrove=マングローブ manhole=マンホール map=地図 maple_tree=カエデ,もみじ
    margarita=マルガリータ marigold=マリーゴールド marshmallow=マシュマロ marsupial=有袋類 martial_arts=武道,格闘技 martini=マティーニ
    mask=マスク,仮面 mast=マスト mastiff=マスティフ matches=マッチ matzo=マッツァー measuring_tape=巻き尺,メジャー meat=肉
    meatball=ミートボール medal=メダル medicine=薬 megalith=巨石 megaphone=メガホン melon=メロン microphone=マイク microscope=顕微鏡
    microwave=電子レンジ military_uniform=軍服 milkshake=ミルクシェイク millipede=ヤスデ mistletoe=ヤドリギ mitten=ミトン
    moccasin=モカシン mojito=モヒート mollusk=軟体動物 money=お金 monitor_lizard=オオトカゲ monorail=モノレール monument=記念碑 moon=月
    moose=ヘラジカ mop=モップ moss=苔 moth=蛾 motocross=モトクロス motorcycle=オートバイ,バイク motorhome=キャンピングカー
    motorsport=モータースポーツ mountain=山 mousetrap=ネズミ捕り mower=芝刈り機 muffin=マフィン mug=マグカップ museum=博物館,美術館
    mushroom=きのこ music=音楽 musical_instrument=楽器 mussel=ムール貝 mustard=マスタード naan=ナン nachos=ナチョス
    nascar=NASCAR,カーレース necktie=ネクタイ nectarine=ネクタリン nest=巣 newfoundland=ニューファンドランド犬 newspaper=新聞
    night_sky=夜空 nightclub=ナイトクラブ nut=ナッツ oak_tree=オーク oar=オール oatmeal=オートミール obelisk=オベリスク ocean=海
    office_supplies=事務用品,文房具 omelet=オムレツ onion=玉ねぎ optical_equipment=光学機器 oranges=オレンジ orchard=果樹園
    orchestra=オーケストラ orchid=蘭 organ_instrument=オルガン origami=折り紙 ostrich=ダチョウ otter=カワウソ outdoor=屋外 oven=オーブン
    owl=フクロウ oyster=牡蠣 pacifier=おしゃぶり paella=パエリア paintball=ペイントボール paintbrush=絵筆 painting=絵画 palm_tree=ヤシの木
    pan=フライパン pancake=パンケーキ,ホットケーキ panda=パンダ papaya=パパイヤ paper_bag=紙袋 parachute=パラシュート parade=パレード
    parakeet=インコ parasailing=パラセーリング park=公園 parking_lot=駐車場 parrot=オウム,インコ passionfruit=パッションフルーツ
    passport=パスポート pasta=パスタ pastry=ペイストリー,焼き菓子 path=小道 patio=中庭,テラス payphone=公衆電話 pea=えんどう豆 peach=桃
    peacock=クジャク peanut=ピーナッツ pear=洋梨,梨 pecan=ピーカンナッツ pelican=ペリカン pen=ペン penguin=ペンギン people=人,人物
    pepper_veggie=ピーマン,唐辛子 pepperoni=ペパロニ peregrine=ハヤブサ performance=公演,パフォーマンス pergola=パーゴラ persimmon=柿
    petunia=ペチュニア phone=電話 piano=ピアノ pickle=ピクルス,漬物 pie=パイ pier=桟橋 pierogi=ピエロギ pig=豚 pigeon=ハト
    piggybank=貯金箱 pillow=枕,クッション pineapple=パイナップル ping_pong=卓球 pipe=パイプ pistachio=ピスタチオ pita=ピタパン
    pitbull=ピットブル pizza=ピザ plant=植物 plate=皿 play_card=トランプ playground=遊び場,公園 pliers=ペンチ plum=プラム,すもも
    podium=演壇,表彰台 poinsettia=ポインセチア poker=ポーカー pole=柱,ポール police_car=パトカー polka_dots=水玉模様 polo=ポロ
    pomegranate=ざくろ pomeranian=ポメラニアン poncho=ポンチョ poodle=プードル pool=プール popcorn=ポップコーン popsicle=アイスキャンディー
    porch=玄関ポーチ porcupine=ヤマアラシ porthole=舷窓 pot_cooking=鍋 potato=じゃがいも poultry=鶏肉 power_saw=電動のこぎり
    prairie_dog=プレーリードッグ pretzel=プレッツェル printed_page=印刷物,書類 printer=プリンター propeller=プロペラ puck=パック
    pudding=プディング,プリン puffer_fish=フグ puffin=パフィン,ツノメドリ pug=パグ pulley=滑車 pumpkin=かぼちゃ puppet=人形,操り人形
    purse=ハンドバッグ,財布 putt=パット puzzles=パズル pyramid=ピラミッド pyrotechnics=花火,火薬 python=ニシキヘビ quesadilla=ケサディーヤ
    quinoa=キヌア rabbit=うさぎ raccoon=アライグマ racquet=ラケット radish=ラディッシュ rafting=ラフティング railroad=鉄道,線路 rainbow=虹
    rake=熊手 rambutan=ランブータン ramen=ラーメン rangoli=ランゴリ raptor=猛禽類 raspberry=ラズベリー rat=ネズミ ratchet=ラチェット
    rattlesnake=ガラガラヘビ raven=カラス receipt=レシート,領収書 record=レコード recreation=レクリエーション red_envelope=お年玉,紅包
    red_wine=赤ワイン refrigerator=冷蔵庫 reptile=爬虫類 restaurant=レストラン retriever=レトリバー rhinoceros=サイ rhubarb=ルバーブ
    rice=米,ご飯 rice_field=田んぼ,水田 rickshaw=人力車 ridgeback=リッジバック rink=スケートリンク risotto=リゾット river=川 road=道路,道
    road_other=道路,道 road_safety_equipment=交通安全用品 rock_climbing=ロッククライミング,クライミング rocket=ロケット rocks=岩,石
    rodent=げっ歯類 rodeo=ロデオ roe=魚卵 rollercoaster=ジェットコースター rollerskates=ローラースケート rollerskating=ローラースケート
    rolling_pin=麺棒 roof=屋根 rope=ロープ rose=バラ rosemary=ローズマリー rotisserie=ロティサリー rottweiler=ロットワイラー
    roulette=ルーレット rowboat=手漕ぎボート rugby=ラグビー ruins=遺跡,廃墟 sack=袋 saddle=鞍 safety_vest=安全ベスト sailboat=ヨット,帆船
    saint_bernard=セントバーナード salad=サラダ salami=サラミ salmon=サーモン,鮭 samba=サンバ samosa=サモサ sand=砂 sand_dune=砂丘
    sandal=サンダル sandcastle=砂の城 sandpiper=シギ sandwich=サンドイッチ sangria=サングリア santa_claus=サンタクロース,クリスマス
    sardine=イワシ sari=サリー satay=サテ sauerkraut=ザワークラウト sausage=ソーセージ saxophone=サックス scallop=ホタテ scarab=スカラベ
    scarecrow=かかし scarf=マフラー,スカーフ schnauzer=シュナウザー scissors=はさみ scone=スコーン scooter=スクーター scoreboard=スコアボード
    scorpion=サソリ scrambled_eggs=スクランブルエッグ screenshot=スクリーンショット,画面写真 screwdriver=ドライバー scuba=スキューバダイビング
    seabass=スズキ seafood=シーフード,海鮮 seahorse=タツノオトシゴ seal=アザラシ sealion=アシカ seashell=貝殻 seasonings=調味料 seat=座席
    seaweed=海藻 seed=種 seesaw=シーソー semi_truck=トレーラー sequoia=セコイア sesame=ごま setter=セッター sewing=裁縫 shark=サメ
    shawarma=シャワルマ shed=物置,小屋 sheep=羊 sheepdog=牧羊犬 shellfish=貝,甲殻類 shellfish_prepared=貝料理,甲殻類料理 shipyard=造船所
    shoes=靴 shopping_cart=ショッピングカート shore=岸 shower=シャワー shrub=低木 sidewalk=歩道 sign=看板,標識 silo=サイロ singer=歌手
    skateboard=スケートボード skateboarding=スケートボード skatepark=スケートパーク skating=スケート skeleton=骨格,骸骨 ski_boot=スキー靴
    ski_equipment=スキー用品 skiing=スキー skull=頭蓋骨 skunk=スカンク sky=空 skydiving=スカイダイビング skyscraper=高層ビル,超高層ビル
    sled=そり sledding=そり遊び slide_toy=すべり台 smokestack=煙突 smoking_item=喫煙具 smoothie=スムージー snail=カタツムリ snake=ヘビ
    snake_other=ヘビ snapdragon=キンギョソウ snapper=フエダイ sneaker=スニーカー snorkeling=シュノーケリング snow=雪 snowball=雪玉
    snowboard=スノーボード snowboarding=スノーボード snowman=雪だるま snowmobile=スノーモービル snowshoe=かんじき soccer=サッカー sock=靴下
    soda=炭酸飲料 sofa=ソファ softball=ソフトボール solar_panel=ソーラーパネル,太陽光パネル sombrero=ソンブレロ souffle=スフレ soup=スープ
    souvlaki=スブラキ spaghetti=スパゲッティ spaniel=スパニエル spareribs=スペアリブ sparkler=線香花火,手持ち花火
    sparkling_wine=スパークリングワイン sparrow=スズメ spatula=フライ返し speakers_music=スピーカー speedboat=モーターボート
    spice=スパイス,香辛料 spider=クモ spiderweb=クモの巣 spinach=ほうれん草 spoon=スプーン sport=スポーツ sports_equipment=スポーツ用品
    sportscar=スポーツカー spotlight=スポットライト springroll=春巻き sprinkler=スプリンクラー squash_sport=スカッシュ squirrel=リス
    stadium=スタジアム,競技場 stained_glass=ステンドグラス stairs=階段 starfish=ヒトデ starfruit=スターフルーツ statue=像,彫像 steak=ステーキ
    steamer_cookware=蒸し器 stereo=ステレオ,オーディオ stethoscope=聴診器 sticky_note=付箋 stingray=エイ stir_fry=炒め物
    stool=スツール stopwatch=ストップウォッチ storefront=店舗,店先 stork=コウノトリ storm=嵐 stove=コンロ,ストーブ straw_drinking=ストロー
    straw_hay=わら,干し草 strawberry=いちご street=通り,街路 street_sign=道路標識 streetcar=路面電車 stretcher=担架
    string_instrument=弦楽器 stroller=ベビーカー structure=建造物 strudel=シュトルーデル stuffed_animals=ぬいぐるみ
    submarine_water=潜水艦 sugar_cube=角砂糖 suit=スーツ suitcase=スーツケース sumo=相撲 sun=太陽 sunbathing=日光浴 sundial=日時計
    sunfish=マンボウ sunflower=ひまわり sunflower_seeds=ひまわりの種 sunglasses=サングラス sunhat=日よけ帽
    sunset_sunrise=夕日,朝日,夕焼け,朝焼け surfboard=サーフボード surfing=サーフィン sushi=寿司 suv=SUV swan=白鳥 swimming=水泳
    swimsuit=水着 swing_playground=ブランコ swivel_chair=回転椅子 sword=剣,刀 swordfish=メカジキ syringe=注射器 tabbouleh=タブレ
    table=テーブル tableware=食器 tachometer=タコメーター taco=タコス taffy=タフィー tambourine=タンバリン tapas=タパス
    tapioca_pearls=タピオカ taro=タロイモ,里芋 tattoo=タトゥー,入れ墨 tea_drink=お茶,紅茶 teapot=ティーポット,急須 teen=ティーンエイジャー,十代
    telescope=望遠鏡 television=テレビ tempura=天ぷら tennis=テニス tent=テント tequila=テキーラ teriyaki=照り焼き terrarium=テラリウム
    terrier=テリア textile=布,織物 theater=劇場,映画館 thermometer=温度計,体温計 thermos=魔法瓶,水筒 thermostat=サーモスタット
    thunderstorm=雷雨 tiara=ティアラ ticket=チケット,切符 tiger=トラ timepiece=時計 tiramisu=ティラミス tire=タイヤ toad=ヒキガエル
    toaster=トースター toaster_oven=オーブントースター toilet_seat=トイレ,便座 tomato=トマト tool=工具,道具 toolbox=工具箱 tornado=竜巻
    tortilla=トルティーヤ tortoise=カメ,リクガメ toucan=オオハシ tower=塔,タワー toy=おもちゃ track_rail=線路 tractor=トラクター
    traffic_light=信号機 trail=山道,遊歩道 train=列車,電車 train_real=列車,電車 train_station=駅 train_toy=おもちゃの電車
    trampoline=トランポリン tramway=路面電車 trash_can=ゴミ箱 treadmill=ランニングマシン tree=木 tricycle=三輪車 tripod=三脚
    trombone=トロンボーン trophy=トロフィー trout=マス truck=トラック trumpet=トランペット tuba=チューバ tulip=チューリップ tuna=マグロ
    tunnel=トンネル turmeric=ターメリック turntable=ターンテーブル turtle=カメ tuxedo=タキシード typewriter=タイプライター ukulele=ウクレレ
    umbrella=傘 underwater=水中 ungulates=有蹄類 urchin=ウニ utensil=調理用具,食器 vacuum=掃除機 van=バン,ワゴン車 vase=花瓶
    vegetable=野菜 vegetation=植生,草木 vehicle=乗り物,車両 vehicle_toy=おもちゃの車 videogame=テレビゲーム,ビデオゲーム vineyard=ぶどう園
    violin=バイオリン vizsla=ビズラ volcano=火山 volleyball=バレーボール vulture=ハゲワシ waffle=ワッフル wagon=荷車
    wakeboarding=ウェイクボード wallet=財布 walrus=セイウチ warship=軍艦 wasabi=わさび washbasin=洗面台 watch=腕時計 water=水
    water_body=水辺 watercraft=船,船舶 waterfall=滝 watering_can=じょうろ watermelon=スイカ watermill=水車 waterpolo=水球
    watersport=ウォータースポーツ waterways=水路 wedding=結婚式 wedding_cake=ウェディングケーキ wedding_dress=ウェディングドレス
    weight_scale=体重計,はかり weimaraner=ワイマラナー wetland=湿地 wetsuit=ウェットスーツ whale=クジラ wheat=小麦,麦 wheel=車輪
    wheelbarrow=手押し車 wheelchair=車椅子 whisk=泡立て器 white_bread=食パン white_wine=白ワイン whiteboard=ホワイトボード willow=柳
    winch=ウインチ wind_turbine=風力発電機,風車 windmill=風車 window=窓 windsurfing=ウインドサーフィン wine=ワイン wine_bottle=ワインボトル
    winter_sport=ウインタースポーツ wonton=ワンタン wood_natural=木,丸太 wood_processed=木材 woodpecker=キツツキ woodwind=木管楽器
    workout=運動,トレーニング worm=ミミズ,虫 wreath=リース,花輪 wrench=レンチ,スパナ wrestling=レスリング xylophone=木琴 yacht=ヨット yarn=毛糸
    yoga=ヨガ yogurt=ヨーグルト yolk=卵黄 zebra=シマウマ zoo=動物園 zucchini=ズッキーニ
    """
}
