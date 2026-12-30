# Game data: map of NTE_Assets

Written by `scripts/update-assets.ps1`: change the script, not this file.

The folder is outside the project: the one `KANTEI_ASSETS` names, else
`Projects/nte-assets` in the home folder (`~/Projects/nte-assets`).

1. Ask `nte tables` first (`--find`, `--describe`, `--text`; see the skill `game-data`).
2. Only when that cannot answer, open one known file. Read a part of it: some have many MB.
3. Never search or list the whole folder, and never edit it.

## DataTable

The game's data tables; `nte tables --find` lists them. 1,119 files, mostly `.json`, 231 MB.

Folders: AdjustTime, AIStronghold, AKConfig, Anomaly, AuctionShop, Avarta, bagel, BidKing, BigEater, Billiards, BreakableActor, Bust, Camera, Challenge, ChapterTip, Character, CityEvent, ClawMachine, CloneSystem, CombatAward, CommonProgress, ConstructionSite, CookSystem, Dating, DefendAthena, Divination, Drop, Drum, EidtPlayerInfo, Equipment, Fish, Food, Fork, Gacha, Gashapon, GashaponLottery, GingerbreadDuel, Guide, GymCommon, Illustrated, InputKeyText, Interact, Inventory, LacrimosaCollection, LikeabilitySystem, Locker, Mail, MapExplore, MapPoint, Matchmaking, MenuWallpaper, MiniGame, MiniMap, Monopoly, Monster, Music, NoteBook, Notice, NounsExplanation, PackData, PlayerInfo, Promise, PropHunt, Racing, Rank, Reaction, RealEstate, ResSummary, ReviewQuest, RobBank, ScratchCard, Selfie, Sequence, Setting, Shop, ShowCase, SimpleQuest, Skill, Sleep, StaminaSystem, StatefulInteractable, StowageTussle, TankBattle, teachguide, Teleport, TetrisGame, TPS, Track, TreasureBox, TreasureHunting, UGC, UIStyle, Updater, Vehicle, Vision, VoiceMsg, Volleyball, WebUrl, YaHaHa.

## DataTable_4N

A few more data tables. 47 files, mostly `.json`, 76 MB.

Folders: AdventureManual, Armor, Awaken, Character, YaHaHa.

## Localization

Every text the game shows: `<language>/game.json`; `nte tables --text` searches the English one. 13 files, mostly `.json`, 152 MB.

Folders: de, en, en-JM, en-MT, es, fr, ja, ko, ru, zh-CN, zh-Hans, zh-Hant.

## Text

Dialogue and interface text tables. 207 files, mostly `.json`, 12 MB.

Folders: Bagel, Dialogue, Gamepad, IntroduceMsg, minimap, PersonalInfo, PhoneCallTest, PlayerSkillDes, Sequence, TakeOrders, UI.

## UI

Interface images. 29,923 files, mostly `.png`, 3,099 MB.

Folders: 3DUI, Ability, Abyss, Achievement, Activity, actwork, AdjustTime, AdventureManual, animated, Appearance, ArcContainment, Awaken, Awards, Bag, bagel, BalatroLike, BedSleep, biandui, BicycleRacing, Bid, Bit, blood, BossRush, Buff, caidan, Chapter, CharacterInfo, CharacterRelive, ChaseQuest, Chat, Cinema, CityEvent, CityLive, cityshop, ClawMachine, CloneSystem, CombatAward, common, compose, consumeItem, Cultivation, dangan, Decompose, DefendNS, DelegateMission, DeliveryCompany, desc, Description, Dialogue, Divination, DiyBoss, duiwudengji, EditPLayerInfo, emote, EndlessTrial, Equip, EquipmentLottery, Fight, FinalTower, Fishing, FlipSign, font, ForkAcquire, ForkShop, Friend, Gacha, GameplayEntrance, Gashapon, GashaponLottery, GingerbreadDuel, Goal_Cultivation, goufang, house, HunterLevel, itemtips, jiajujiaohu, joystick, Kaleidoscope, L10NDownload, LampStory3, LevelClock, likeability, LittleAnimal, loading, Login, Mahjong, Mail, main, Manual, Message, Meta, miaozhun, minimap, Mobile, MonsterManual, Monthcard, MotorboatCollect, MotorboatRace, MultiRewardsActivity, MusicDoll, name, NoteBook, Notice, Offer, paimai, PeekabooTVExit, PianoPlay, Player, PlayerInfo, Prison, PrisonFight, PropHunt, Pukaland, PVERogueLike, QieTing, qihai, qipao, QTE, Quest, QuestMoviesDownload, QuickMenuSettings, QuickUse, Qustionnaire, RaceCar, Racing, RandomEvent, Rank, Relive, Report, RobBank, ScratchCard, ScrollMessage, selfie, SelfieActivity, setting, Shop, Sin, Skill, SocialSettings, store, SystematicGameFeatureUnlock, TakeOrders, TankBattle, Taxi, teachguide, Tetris, text-image, TreasureBox, TrialCharacter, Tycoon, UICustom, Updater, Vehicle, Video, VideoTransition, VisionAward, VisionExplore, VisionMessage, Volleyball, Wiku, WishingFountain, Wooden, World, WorldBoss, WorldLevel, yindao, YINeng, yinengjiaju_Anomaly, yisefanying, yixiangxiaochu, zyhz.

## UI_Icon

Item, skill and character icons. 6,373 files, mostly `.png`, 565 MB.

Folders: Appearance, Attribute, AvatarFrame, AvatarImage, Awaken, Decoration, Fish, Fork, furniture, Item, item_100, item_512, kongmu, Skill, track.
