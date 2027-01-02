# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# Words to compare shaping with (compare_shaping.sh): real ones, each letter
# alone, with signs and with another below it, then thousands made up from a
# fixed seed. Writes DIR/<script>.txt:
#   python3 tools/shaping_words.py DIR src/scripts.dovy
import random,sys,unicodedata
C=sys.argv[1]; random.seed(7)
real={
'deva':'नमस्ते दुनिया हिन्दी क्षत्रिय ज्ञान श्री प्रार्थना कर्म धर्मार्थ विद्यार्थी राष्ट्र द्वितीय स्त्री र्क क्र ट्र कि र्कि क्कि स्थिति शक्ति कृपया संस्कृतम् ऋषि ड्राइवर क़लम ज़िन्दगी फ़िल्म हैं में नहीं छुट्टी अर्थशास्त्र उत्कृष्ट वर्षा ब्राह्मण मूर्ति क्‍ष क्‌ष र्‍य',
'beng':'বাংলা বাংলাদেশ স্বাধীনতা কৃষ্ণ রাষ্ট্র কর্ম প্রার্থনা জ্ঞান ক্ষমা বিদ্যার্থী কো কৌ কি কে র‍্যাব ধর্ম শক্তি স্ত্রী ব্রাহ্মণ দ্বিতীয় হৃদয় ৎ য়',
'guru':'ਪੰਜਾਬੀ ਸਤਿ ਸ੍ਰੀ ਅਕਾਲ ਗੁਰਮੁਖੀ ਪ੍ਰੀਤ ਸਿੰਘ ਹੈ ਵਿੱਚ ਖ਼ਬਰ ਪੜ੍ਹ ਸ੍ਵੈ ਕਿ',
'gujr':'ગુજરાતી નમસ્તે ક્ષત્રિય જ્ઞાન શ્રી પ્રાર્થના કર્મ વિદ્યાર્થી રાષ્ટ્ર સ્ત્રી કિ શક્તિ દ્વારા',
'orya':'ଓଡ଼ିଆ ନମସ୍କାର ଭାରତ କର୍ମ ପ୍ରାର୍ଥନା ଜ୍ଞାନ କ୍ଷମା ବିଦ୍ୟାର୍ଥୀ ରାଷ୍ଟ୍ର ସ୍ତ୍ରୀ କୋ କୌ କୈ କି',
'taml':'தமிழ் வணக்கம் ஸ்ரீ கொ கோ கௌ கி கு க்ஷ நன்றி இந்தியா ஔ',
'telu':'తెలుగు నమస్కారం క్షత్రియ జ్ఞానం శ్రీ ప్రార్థన కర్మ విద్యార్థి రాష్ట్రం స్త్రీ కై కి',
'knda':'ಕನ್ನಡ ನಮಸ್ಕಾರ ಕ್ಷತ್ರಿಯ ಜ್ಞಾನ ಶ್ರೀ ಪ್ರಾರ್ಥನೆ ಕರ್ಮ ವಿದ್ಯಾರ್ಥಿ ರಾಷ್ಟ್ರ ಸ್ತ್ರೀ ಕೋ ಕೊ ಕೀ ರ‍್ಕ',
'mlym':'മലയാളം കേരളം നമസ്കാരം ക്ഷത്രിയ ജ്ഞാനം ശ്രീ പ്രാർത്ഥന പ്രാര്‍ത്ഥന കർമ്മം വിദ്യാർത്ഥി രാഷ്ട്രം സ്ത്രീ ക്ര ക്ല ക്വ ക്യ സ്വാതന്ത്ര്യം കൊ കോ കൌ കൈ കെ കി കു കൃഷ്ണൻ ന്റെ എന്റെ റ്റ പാറ്റ അവൻ അവന്‍ അവൾ നീർ ഹൃദയം സ്റ്റേഷൻ ബ്രാഹ്മണൻ ദ്വിതീയ ൎക മാർഗ്ഗം ഭാര്യ',
'khmr':'ភាសាខ្មែរ សួស្តី កម្ពុជា ព្រះរាជាណាចក្រ ក្រុងភ្នំពេញ ស្រី ប្រទេស កើត កៀ កោ កៅ ស្ត្រី អង្គរ ញ៉ាំ ប៊ី',
'sinh':'සිංහල ශ්‍රී ලංකාව ආයුබෝවන් ක්‍රියාව කෝ කො කෞ කේ කෙ කෛ කි කී කු කූ කෘ කෲ ර්‍ම ධර්‍මය ක්‍ය විද්‍යාව ප්‍රශ්නය ක්ෂ ක්‍ෂ ඥාන ජාත්‍යන්තර රු රූ ළු ලූ දූ ශාස්ත්‍රීය ස්තුතියි කාර්‍ය්‍ය ඬ ද්‍ව ර්‍ක්‍ය',
'tibt':'བོད་ བོད་སྐད་ བཀྲ་ཤིས་བདེ་ལེགས། ཧཱུྃ ཨོཾ་མ་ཎི་པདྨེ་ཧཱུྃ། སྒྲུབ་ རྒྱལ་ བརྒྱད་ སྤྱོད་ གྲྭ་ རྫོང་ཁ་ རྗེ་ སྐྱེས་ ལྷ་ས་ གངས་ ཀྵ ཧྲཱིཿ བཛྲ་ སཏྭ་ པཎྜི་ཏ་ ཁྲོཾ ཕྱྭ ༄༅། ༡༩༥༩ རླུང་ ཨཱཿ ཙྪ རྐྱེན་',
'mymr':'မြန်မာ မင်္ဂလာပါ ကျေးဇူးတင်ပါတယ် ရန်ကုန် အင်္ဂလိပ် ကြောင့် ဗုဒ္ဓ သတ္တဝါ ပြည်ထောင်စု သမ္မတ ကို နှင့် မြွေ လျှော့',
'java':'ꦲꦏ꧀ꦱꦫ ꦗꦮ ꦧꦱꦗꦮ ꦱꦸꦒꦼꦁ ꦫꦮꦸꦃ ꦏꦿꦠꦺꦴꦤ꧀ ꦥꦿꦩꦸꦏ ꦔꦪꦺꦴꦒꦾꦏꦂꦠ ꦱꦸꦫꦏꦂꦠ ꦤꦸꦱꦤ꧀ꦠꦫ ꦏꦽ ꦥ꧀ꦭꦼ',
'bali':'ᬅᬓ᭄ᬱᬭ ᬩᬮᬶ ᬩᬲᬩᬮᬶ ᬑᬁ ᬲ᭄ᬯᬲ᭄ᬢ᭄ᬬᬲ᭄ᬢᬸ ᬓ᭄ᬭᬫ ᬧ᭄ᬭᬡ ᬤᬾᬯ ᬓᭀ ᬥᬃᬫ',
'sund':'ᮃᮊ᮪ᮞᮛ ᮞᮥᮔ᮪ᮓ ᮘᮞ ᮕᮢᮘᮥ ᮊᮦ ᮊᮧ ᮊᮤᮀ ᮊᮨᮂ','cham':'ꨌꩌ ꨀꨇꩉ ꨣꨮꩀ ꨆꨴ ꨆꨯ ꨆꨳꨩ',
'lana':'ᩃᩣ᩠ᨶᨶᩣ ᨲ᩠ᩅᩫᨾᩮᩬᩥᨦ ᨠᩥ᩠ᨶ ᨡᩮᩢᩣ ᨣᩣᩴᨾᩮᩬᩥᨦ ᨽᩣᩈᩣ ᨻᩕᩡ ᨩ᩠ᨿᨦᩉ᩠ᨾᩲ᩵ ᩈ᩠ᩅᩢᩔᨯᩦ','bugi':'ᨅᨔ ᨕᨘᨁᨗ ᨒᨚᨈᨑ ᨆᨀᨔᨑ ᨅᨙᨔᨗ',
'batk':'ᯅᯖᯂ᯲ ᯖᯬᯅ ᯅᯩ ᯅᯪᯂ᯲ ᯔᯉᯮᯰ','rjng':'ꤽꤺ ꤼꤽ꥓ ꤰꥇꥏ','tglg':'ᜊᜌ᜔ᜊᜌᜒᜈ᜔ ᜉᜒᜎᜒᜉᜒᜈᜐ᜔ ᜃᜓ','tavt':'ꪼꪕꪒꪾ ꪎꪳ ꪁꪫꪱꪣ ꪼꪒ꫁'}
tab=[]
v=[int(x,16) for x in open(sys.argv[2]).read().split('"""')[1].split()]; last=0
for i in range(0,len(v),3):
  a=v[i]+last; last=a+v[i+1]
  for c in range(a,last+1): tab.append((c,v[i+2]//16))
R=dict(deva=(0x900,0x97f),beng=(0x980,0x9fe),guru=(0xa00,0xa75),gujr=(0xa80,0xaf1),orya=(0xb00,0xb77),taml=(0xb80,0xbfa),telu=(0xc00,0xc7f),knda=(0xc80,0xcf2),khmr=(0x1780,0x17dd),mymr=(0x1000,0x109d),mlym=(0xd00,0xd7f),sinh=(0xd81,0xdf3),tibt=(0xf00,0xfc6),
  tglg=(0x1700,0x171f),hano=(0x1720,0x1736),buhd=(0x1740,0x1753),tagb=(0x1760,0x1773),tale=(0x1950,0x1974),talu=(0x1980,0x19df),bugi=(0x1a00,0x1a1f),
  lana=(0x1a20,0x1aad),bali=(0x1b00,0x1b7e),sund=(0x1b80,0x1bbf),batk=(0x1bc0,0x1bff),kali=(0xa900,0xa92f),rjng=(0xa930,0xa95f),java=(0xa980,0xa9df),
  cham=(0xaa00,0xaa5f),tavt=(0xaa80,0xaadf),pauc=(0x11ac0,0x11af8),maka=(0x11ee0,0x11ef8),kawi=(0x11f00,0x11f59),hmng=(0x16b00,0x16b8f),hmnp=(0x1e100,0x1e14f),rohg=(0x10d00,0x10d39))
for k,(a,b) in R.items():
  cs=[(c,g) for c,g in tab if a<=c<=b]; g={}
  # Those the table leaves out too, in the scripts added last.
  if k in list(R)[13:]: cs+=[(c,0) for c in range(a,b+1) if c not in dict(tab) and unicodedata.category(chr(c))!='Cn']
  for c,x in cs: g.setdefault(x,[]).append(c)
  let=g.get(1,[])+g.get(15,[])*6 or [c for c,_ in cs]; H=(g.get(4) or g.get(25) or [0])[0] if k!='guru' else 0xa4d
  # The other scripts of South-East Asia may have a character that stacks, or none.
  if a>=0x1700 and k not in('khmr','mymr'): H=(g.get(18) or g.get(19) or g.get(4) or [0])[0]
  # In Tibetan the letters below have characters of their own.
  under=lambda c: chr(H)+chr(c) if k!='tibt' else chr(c+0x50) if 0xf40<=c<=0xf6a else chr(random.choice(g[16]))
  if not H and k!='tibt' and a>=0x1700: under=lambda c: chr(random.choice(g.get(16) or g.get(36) or signs or let))
  signs=[c for c,x in cs if x not in(1,15,2,10,4,18,19)+(25,)*(k=='sinh')]
  w=real.get(k,'').split()
  for c in let:
    w.append(chr(c))
    for m in signs: 
      if random.random()<.25: w.append(chr(c)+chr(m))
    for d in let:
      if random.random()<.5: w.append(chr(c)+under(d))
  for _ in range(2500):
    s=chr(random.choice(let+g.get(2,[])))
    for _ in range(random.choice((0,1,1,2,3))): j=random.choice(['']*8+['\u200d','\u200c']); u=under(random.choice(let)); s+=u[:-1]+j+u[-1]
    for _ in range(random.choice((0,1,1,2))): s+=chr(random.choice(signs or let))
    if random.random()<.1: s+=chr(H) if H else '\u0f84' if k=='tibt' else ''
    if random.random()<.3: s+=chr(random.choice(let))
    w.append(s)
  for _ in range(400): w.append(''.join(chr(random.choice(cs)[0]) for _ in range(random.randint(1,5))))
  open(f'{C}/{k}.txt','w').write('\n'.join(dict.fromkeys(w))+'\n')
