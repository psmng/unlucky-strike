/* 사주 성격 테스트: 만세력(사주 원국) 계산 + 10문항 오행 성향 테스트. 모든 계산은 브라우저에서. */
(function () {
  "use strict";

  // ---- 만세력 계산 -------------------------------------------------------
  // 12절(소한~대설) 시각: 1900~2100년, 해마다 1월 1일 0시(UTC)부터의 분을 36진수 4자리로.
  // 천문 계산(VSOP87, 겉보기 황경)으로 만들었고 한국천문연구원 발표 시각과 분 단위로 맞습니다.
  var TERMS = "05a4121s1z4m2wpt3uvv4tjr5sha6rdf7pxh8nyd9legaidk05jt12bg1zeb2wzk3v5r4ttp5sr86rna7q7a8o879lobainh05tr12le1zo82x9e3vff4u385t0n6rwm7qgn8ohl9lxuaix5063k12v71zxz2xj23vp24ucv5tad6s6g7qqi8ori9m7paj6z06dd1350207s2xsv3vyv4ump5tk86sgc7r0e8p1c9mhhajgp05j312as1zdm2wyr3v4q4tsi5spw6rlx7q5y8o6w9ln2aimb05sp12kg1znc2x8j3vel4u2d5szs6rvs7qfs8ogr9lwzaiw9062n12ub1zx32xi73vo64ubx5t9b6s5c7qpe8oqf9m6oaj5z06cd133z206q2xrs3vxr4ulj5tj06sf37qz48p039mgaajfk05hx129l1zcd2wxi3v3j4tre5sow6rkz7q4z8o5v9lm1ailb05rq12jf1zm92x7b3vd84u0x5sy96ru97qea8of99lvhaiut061912sy1zvr2xgt3vmo4uae5t7t6s3x7qo18op39m5baj4k06av132h20592xqc3vwb4uk45thl6sdp7qxu8oyv9mf3ajeb05gm12871zax2ww03v1z4tpq5sn36rj47q378o489lkiaijt05q712ht1zkk2x5m3vbk4tzc5swr6rst7qcx8odz9lubaitp060412rp1zuc2xf93vl34u8s5t686s2c7qmh8onl9m3yaj3c069s131e20412xoy3vuq4uie5tfu6sbz7qw58ox89mdiajcu05f9126y1z9p2wuq3v0m4tob5slq6rhu7q208o329ljdaiip05p412gt1zjl2x4l3vae4txz5sv86rr87qbc8ocg9lsvaisa05yr12qf1zt62xe53vjy4u7l5t4x6s0y7ql48om99m2oaj22068h1302202r2xnr3vtn4uhf5tev6say7qv38ow59mchajbu05ea125w1z8l2wtl3uzg4tn65skj6rgk7q0m8o1n9lhxaihb05nt12fi1zia2x3a3v954twv5sua6rqd7qai8obl9lrxairb05xq12pc1zs02xcy3viq4u6f5t3u6s017qk98olf9m1saj15067h12z2201o2xml3vse4ug25tdi6s9o7qty8ov49mbhajat05d5124p1z7c2wsb3uy64tlx5sjd6rfj7pzs8o0z9lheaigs05n612eq1zhc2x263v7w4tvi5ssu6row7q948oad9lqwaiqf05wx12oi1zr22xbu3vhh4u515t2e6ryk7qiu8ok39m0laj02066j12y4200p2xlj3vr84uet5tc86s8g7qsq8oty9maeaj9t05ca123x1z6k2wrf3ux44tkn5shw6rdx7py48nzb9lfraif805lq12df1zg52x113v6r4tua5srk6rnl7q7t8o929lpkaip305vk12n51zpq2xak3vga4u3u5t166rx97qhh8oir9lzaaiys065912wt1zzd2xk63vpv4udg5tas6s6w7qr38osa9m8qaj8605an12291z4v2wpr3uvi4tj65sgl6rcq7pwy8ny49lejaidz05kg12c41zeq2wzk3v574tsq5sq16rm47q6c8o7l9lo3aink05u212lp1zoa2x923veo4u265szi6rvo7qg08ohc9lxuaix9063n12v51zxp2xij3vo94ubv5t9a6s5j7qpx8or99m7raj76059k12111z3k2wod3uu34thn5sey6rb27pvc8nwn9ld7aicq05j712ar1zda2wy13v3n4tr75sok6rkp7q508o6d9ln0aimm05t412km1zn22x7p3vd94u0s5sy76rug7qeu8og99lwwaiwh063012uj1zx02xhn3vn44uak5t7w6s447qoh8opu9m6faj5y058g12021z2m2wnd3usy4tgf5sdr6r9y7puc8nvq9lccaibw05ie12a01zcl2wxc3v2v4tq95sng6rji7q3u8o5a9llzailn05s712js1zmb2x6z3vch4tzv5sx36rt77qdj8oez9lvnaiv9061r12tb1zvs2xgi3vm44u9n5t706s377qnk8oox9m5jaj54057m11z71z1q2wmg3us14tfi5scr6r8t7pt28nud9layaiak05h4128s1zbd2ww33v1m4tp15smb6rig7q2s8o459lkraikc05qu12ie1zkw2x5k3vb34tyj5svw6rs57qcl8oe19luoaiu8060o12s61zum2xf93vks4u895t5k6s1q7qm58onk9m47aj3q056511xn1z032wks3uqd4tdv5sb86r7f7pru8ntb9la0ai9l05g3127l1z9z2wuk3v014tnf5skp6rgv7q1a8o2s9ljkaija05pu12hd1zjr2x493v9l4twx5su66rqe7qau8occ9lt3aisq05za12qt1zt72xdr3vj64u6l5t3x6s077qkq8om89m2yaj2j055211wm1yz22wjp3up44tcg5s9n6r5r7pq58nrm9l8dai8105el12671z8p2wtb3uyq4tm15sj76rfb7pzq8o199li3aihs05oc12fu1zi72x2r3v864tvk5ssu6rp27q9k8ob49lrxairn05y612po1zs02xcj3vhy4u5c5t2m6rys7qj78oko9m1eaj12053m11v71yxm2wi73unm4tb15s8c6r4k7pp08nqi9l78ai6w05dg12511z7h2ws03uxd4tko5shy6re57pyn8o079lh0aigq05na12eu1zh92x1r3v734tuc5srk6rns7q8c8o9y9lqqaiqd05wu12ob1zqo2xb83vgn4u415t1d6rxo7qi98ojx9m0qaj0e052v11ua1ywn2wh63uml4t9y5s776r3d7pnt8npf9l6aai6205cn12451z6h2wqy3uwa4tjj5sgr6rcy7pxf8nz29lfzaift05me12dw1zg52x0j3v5s4tt35sqe6rmq7q7c8o909lpwaipp05wa12nt1zq42xai3vfr4u305t086rwg7qh08oim9lzfaiz5051q11ta1yvp2wg73uli4t8q5s5y6r257pmo8nob9l57ai4x05bi12321z5f2wpx3uv74tie5sfj6rbp7pw88nxx9levaieq05lc12cv1zf62wzl3v4u4ts05sp56rlb7q5u8o7h9lodaio505uq12m71zoi2x8x3ve84u1j5syu6rv37qfo8oha9ly5aixw050h11rz1yub2wer3uk24t7c5s4k6r0q7pl78nmt9l3nai3f05a2121m1z3y2woe3utm4tgs5sdz6ra67puq8nwe9ldaaid105jl12b11zdb2wxo3v2w4tq55snf6rjs7q4i8o6b9ln9ain005ti12kw1zn42x7h3vcp4tzy5sx76rth7qe38ofu9lwraiwj04z111qg1ysp2wd23uia4t5j5s2s6qz17pjn8nlf9l2gai2a058w120c1z2j2wmt3ury4tf45scb6r8l7pt98nv39lc6aic505it12ab1zci2wwq3v1r4tou5sm06ri97q2x8o4q9llrailm05s912jr1zm02x6a3vbf4tyj5svr6rs27qcs8oem9lvnaivh04y311pl1yrw2wca3uhg4t4k5s1o6qxu7pig8nk89l1aai17057v11zf1z1q2wm33ur94teb5sbd6r7i7ps28ntv9layaiaw05hj12901zb82wvi3v0n4tnt5sl16rhb7q208o3u9lkxaiku05rh12ix1zl42x5f3val4txs5sv06rr97qbu8odj9luiaiud04x111oj1yqt2wb53ugb4t3h5s0o6qwx7phj8nja9l08ai03056q11y91z0j2wkt3upw4td05sa76r6i7pr88nt29la4aia005gn12841zab2wuk3uzn4tmq5sjv6rg67q0w8o2r9ljsaijm05q512hj1zjp2x3y3v934tw95sth6rpu7qam8ocj9ltlaitg04vz11nc1ypg2w9q3uev4t205rz76qvg7pg58ni19kz5ahz4055s11x81yzc2wji3uoj4tbl5s8p6r4y7ppn8nrj9l8pai8p05fd126s1z8u2wsw3uxu4tkv5si36reh7pzc8o1c9liiaiig05p312gj1zin2x2r3v7q4tur5srx6ro87q908oax9ls1airy04um11m31yoa2w8i3udi4t0h5rxk6qts7pei8ngf9kxlahxl054911vq1yxv2wi13un04t9y5s716r3a7po28nq29l7bai7e05e4125k1z7o2wrt3uwr4tjq5sgt6rd17pxr8nzp9lgwaigw05nk12f01zh42x193v694tta5sqg6rms7q7i8o9f9lqlaiqk04t811kp1ymu2w713uc24sz35rw86qsi7pd88nf49kw9ahwa053011uj1ywq2wgw3ulu4t8t5s5w6r247pmv8not9l60ai5z05cm12411z642wq83uv64ti75sfd6rbs7pwp8nyr9lfzaify05mj12dw1zfy2x023v524ts55spc6rlp7q6i8o8j9lpqaipq04sc11jq1yls2w5w3uaw4sxx5rv26qrc7pc58ne59kvfahvh052611tl1yvl2wfl3ukf4t7e5s4j6r0w7pls8nnw9l58ai5d05c5123l1z5m2wpl3uud4th95sed6raq7pvm8nxo9leyaiez05lp12d41zf72wz83v424tqz5so26rkf7q5b8o7e9looaiop04rd11it1ykw2w503u9x4swu5rtv6qq47pay8nd19kudahuh051711so1yur2weu3ujp4t6l5s3k6qzr7pkj8nml9l3yai4205as12251z452wo53usz4tfw5sd06r9c7pu88nwd9ldpaidt05ki12bw1zdw2wxv3v2r4tpq5smv6rj87q418o619lnaaind04q311hj1yjl2w3m3u8h4sve5rsh6qos7p9l8nbl9ksuahsx04zn11r31yt52wd33uhv4t4p5s1s6qy57pj38nl99l2nai2r059g120u1z2u2wmt3urk4tef5sbi6r7v7psu8nuz9lccaice05j112ac1zcb2wwa3v144to05sl36rhg7q2e8o4l9llyaim204oq11g21yhz2w1y3u6r4stn5rqq6qn17p7y8na49krkahrs04yl11q01yry2wbu3ugk4t3e5s0f6qwp7phl8njq9l16ai1e058611zl1z1i2wlc3upz4tcs5s9u6r6a7pra8ntj9lazaib505hw129a1zb92wv63uzw4tmq5sjt6rg77q158o3c9lkqaikv04nm11f11yh32w123u5u4ssn5rpn6qlx7p6s8n8y9kqeahqk04xc11or1yqq2wan3ufc4t235rz36qvf7pge8nio9l07ai0g057811ym1z0k2wkf3up54tby5s906r5e7pqc8nsj9l9zaia505gw128a1za72wu43uyu4tlp5sis6rf57q038o299ljoaijt04mk11dy1yfx2vzt3u4j4srd5rof6qks7p5r8n7y9kpeahpl04wd11ns1yps2w9p3ued4t155ry66quj7pfi8nhr9kz8ahze056311xe1yza2wj33unr4taj5s7l6r417pp58nri9l90ai9605fu12731z8x2wsq3uxf4tkb5shf6rdu7pyw8o179liqaiix04ln11cz1yeu2vyn3u3b4sq45rn66qji7p4h8n6r9kobahol04ve11mr1yok2w883ucq4sze5rwe6qst7pdw8nga9kxxahya055511wi1yyc2wi13umj4t965s676r2n7pnr8nq49l7nai7x05ep12631z7z2wrq3uwa4tiy5sfw6rc97pxb8nzo9lh8aihh04k911bm1ydj2vxc3u1x4sol5rlh6qhs7p2s8n559kmsahn404tz11le1ynb2w743ubp4syc5rv96qrj7pch8net9kwgahws053m11uy1ywr2wgh3ul14t7q5s4p6r137pm48noh9l62ai6d05d6124j1z6d2wq33uuo4thg5sei6rax7pvy8ny89lfraig004iu11a81yc52vvy3u0k4sna5rka6qgo7p1o8n3y9klhahlq04si11jw1ylr2w5h3u9y4swk5rtj6qpz7pb58ndl9kv8ahvj052b11tm1yvf2wf43ujn4t6c5s3d6qzv7pl28nnj9l55ai5f05c4123d1z542wot3ute4tg45sd56r9l7puq8nx69leuaif504hw11951yaw2vuk3tz24slp5rip6qf47p088n2q9kkhahkx04rs11j51ykw2w4i3u8x4svj5rsi6qox7pa28ncj9ku9ahuo051j11sv1yul2we63uij4t535s216qyi7pjq8nm99l40ai4d05b7122j1z4b2wny3usd4tez5sbx6r8d7ptj8nw19ldqaie404gy118b1ya62vtw3tyd4skz5rhv6qe77oz98n1p9kjgahjv04qq11i31yjv2w3h3u7v4sud5rr86qnl7p8q8nb99kt2ahtk050g11rs1ytj2wd33uhi4t435s126qxi7pio8nl59l2uai3905a3121f1z372wmt3ur94tdw5sav6r7a7pse8nut9lchaicu04fo11711y8t2vsg3twu4sje5rga6qco7oxt8n0b9ki1ahif04pb11go1yih2w243u6j4st25rpz6qmf7p7l8na49krvahs904z111qa1yrz2wbk3ufy4t2i5rzg6qvw7ph68njr9l1jai1x058o11zw1z1j2wl33uph4tc45s946r5k7pqs8ntd9lb5aibl04ee115o1y7d2vqx3tvb4shx5rew6qbb7owh8mz09kgtahhb04o711fi1yh52w0k3u4s4sr85ro46qkl7p5v8n8i9kqeahqx04xu11p51yqt2wa83ueg4t0x5rxu6que7pfq8nid9l07ai0m057h11ys1z0i2wk13uoc4tau5s7q6r467ppg8ns29l9waiac04d6114h1y662vpq3tu04sgf5rd86q9m7out8mxg9kfeahfy04mv11e71yfw2vzf3u3q4sq65rn16qjg7p4o8n7c9kp9ahpt04wp11nz1ypl2w913udb4szs5rwp6qt57pef8nh29kyyahzg056c11xm1yz92wip3umy4t9h5s6g6r2x7po68nqr9l8lai9304bz113c1y532vom3tsx4sff5rcd6q8u7ou28mwo9keiahez04lw11d71yev2vya3u2h4sov5rlp6qi77p3j8n6a9ko8ahor04vm11mv1yoh2w7w3uc34syj5rvh6qs17pdf8ng69ky4ahym055f11wm1yy72whn3ulx4t8g5s5e6r1w7pn78npx9l7vai8e04b9112i1y422vng3trm4se05rau6q797osk8mva9kdaahdy04ky11ca1ydv2vx73u1b4sno5rkj6qh17p2d8n559kn4ahnq04uo11lz1ynk2w6w3uaz4sxc5ru66qqo7pc28neu9kwtahxd054911vj1yx52wgj3uko4t715s3v6r0b7plm8nod9l6cai6x049u11151y2t2vma3tqi4scw5r9q6q647ore8mu49kc3ahcq04jo11ay1ycj2vvv3tzz4sma5rj26qfg7p0s8n3k9klmahma04t811ki1ym22w5c3u9g4svt5rsp6qp87pal8ndc9kvbahvw052t11u21yvn2wf03uj64t5m5s2j6qz27pke8nn39l51ai5l048h10zr1y1c2vkp3tot4sb45r7w6q4d7opp8msh9kaiahb404i2119d1yax2vu93tyc4skn5rhh6qe07ozh8n2c9kkfahl004ru11j11yki2w3s3u7w4su95rr56qnp7p968nc29ku6ahus051n11ss1yu82wdh3uhk4t3x5s0s6qxb7pip8nlk9l3pai4d047c10yk1y022vjb3tne4s9r5r6m6q357ook8mre9k9jahaa04hb118l1ya22vt73tx44sjb5rg46qcm7oy38n119kj7ahjy04qz11ia1yjs2w2y3u6v4st15rpu6qmf7p7x8nav9kt0ahto050m11rw1ytg2wcr3ugt4t335rzx6qwf7phu8nkr9l2vai3k046i10xs1xzc2vin3tmn4s8u5r5i6q1w7on98mq59k8bah9404g5117g1y902vs83tw94sih5rf86qbp7ox48n019ki7ahiy04px11h61yin2w1u3u5v4ss65rp16qlk7p6z8n9v9krzahso04zm11qv1ysc2wbk3ufk4t1u5ryo6qv67pgk8nje9l1hai25045410we1xxy2vh83tl94s7k5r4e6q0y7omf8mpa9k7dah8204f011691y7p2vqv3tut4sh05rds6qac7ovv8myv9kh3ahhs04op11fu1yh82w0d3u4a4sqh5rnb6qjx7p5i8n8j9kqqahrf04yb11pf1yqs2w9y3udy4t095rx56qtr7pfa8nia9l0iai19044710vd1xwq2vft3tjn4s5t5r2j6pz07oki8mni9k5sah6n04dq114z1y6d2vpe3tt64sfa5rc16q8l7ou68mx99kfjahgd04nd11em1yfz2vz23u2v4soz5rlr6qic7p3y8n719kpbahq304x211oa1ypo2w8s3ucm4syq5rvf6qrw7pde8nge9kypahzi042j10tt1xva2veg3tic4s4i5r186pxp7oj78mm89k4jah5e04ch113q1y532vo53try4se25rar6q797oss8mvu9ke7ahf304m611de1yer2vxs3u1k4sno5rkf6qh07p2k8n5l9knuahoo04vo11mx1yoc2w7g3ubc4sxj5rud6qqz7pcj8nfk9kxsahyk041k10su1xua2vde3th74s3a5qzz6pwg7ohz8ml19k3cah4604b8112h1y3x2vmz3tqs4scu5r9k6q647orr8mux9kdaahe304l111c61ydh2vwj3u0e4sml5rje6qg17p1p8n4v9kn8aho204v011m41yne2w6e3ua84swd5rt46qpn7pb88neb9kwoahxk040m10ru1xt62vc53tfy4s225qyu6pvf7oh18mk59k2jah3g04ak111s1y332vlz3tpn4sbn5r8d6q4z7oqn8mtv9kcaahd704ka11bi1yct2vvq3tzd4slc5ri06qem7p0b8n3i9klwahmr04tr11ky1yma2w5b3u934sv65rrw6qoh7pa48ndb9kvpahwl03zm10qt1xs52vb53tew4s0v5qxh6ptw7ofg8mim9k13ah230498110g1y1r2vkp3toc4sab5r6y6q3g7op28ms99kaqahbo04iq119x1yb62vu33txs4sjv5rgn6qda7oyx8n239kkiahle04sg11jn1yky2w3v3u7k4stl5rqa6qmt7p8f8nbi9ktvahur";
  var TERM_FIRST = 1900, TERM_LAST = 2100;
  // 한국 표준시 변천(서머타임 포함): [이 시각(UTC, 1970년부터 분)부터, UTC와의 차(분)].
  var TZ = [
    [-36816480, 508], [-32479680, 510], [-30506880, 540],
    [-11353500, 600], [-11203800, 540], [-10912860, 600], [-10681080, 540],
    [-10390140, 600], [-10156920, 540], [-9814140, 600], [-9632760, 540],
    [-8302140, 510], [-7711680, 570], [-7528860, 510], [-7163040, 570], [-6971580, 510],
    [-6659040, 570], [-6457500, 510], [-6134880, 570], [-5933340, 510], [-5610720, 570],
    [-5409180, 510], [-5086560, 570], [-4885020, 510], [-4415520, 540],
    [9126300, 600], [9348060, 540], [9650460, 600], [9872220, 540]
  ];
  var STEMS = "갑을병정무기경신임계";
  var STEMS_HANJA = "甲乙丙丁戊己庚辛壬癸";
  var BRANCHES = "자축인묘진사오미신유술해";
  var BRANCHES_HANJA = "子丑寅卯辰巳午未申酉戌亥";
  var ANIMALS = ["쥐", "소", "호랑이", "토끼", "용", "뱀", "말", "양", "원숭이", "닭", "개", "돼지"];
  // 오행 번호: 0 목, 1 화, 2 토, 3 금, 4 수
  var STEM_ELEMENT = [0, 0, 1, 1, 2, 2, 3, 3, 4, 4];
  var BRANCH_ELEMENT = [4, 2, 0, 0, 2, 1, 1, 2, 3, 3, 2, 4];

  function mod(a, n) { return ((a % n) + n) % n; }

  function daysFromCivil(y, m, d) { // 1970-01-01부터의 일수 (그레고리력)
    return Math.floor(Date.UTC(y, m - 1, d) / 86400000);
  }

  function termMinutes(year, i) { // i: 0 소한, 1 입춘, ... 11 대설
    if (year < TERM_FIRST || year > TERM_LAST) return null;
    var p = ((year - TERM_FIRST) * 12 + i) * 4;
    return daysFromCivil(year, 1, 1) * 1440 + parseInt(TERMS.slice(p, p + 4), 36);
  }

  function utcOffset(localMinutes) { // 그 시각 한국 시계의 UTC 차(분)
    var off = TZ[0][1];
    for (var i = 0; i < TZ.length; i++) {
      if (localMinutes - TZ[i][1] >= TZ[i][0]) off = TZ[i][1]; else break;
    }
    return off;
  }

  function pillar(index) {
    index = mod(index, 60);
    var s = index % 10, b = index % 12;
    return { index: index, stem: s, branch: b, name: STEMS[s] + BRANCHES[b], hanja: STEMS_HANJA[s] + BRANCHES_HANJA[b] };
  }
  function pillarOf(stem, branch) { // 천간·지지 번호로 60갑자 번호 찾기
    for (var i = 0; i < 60; i++) if (i % 10 === stem && i % 12 === branch) return pillar(i);
    return null;
  }

  // input: { year, month, day, hour, minute (시간 모르면 hour = null), longitude, yajasi }
  function compute(input) {
    var y = input.year, m = input.month, d = input.day;
    if (y < TERM_FIRST || y > TERM_LAST) return null;
    var dayCount = daysFromCivil(y, m, d);
    var hasTime = input.hour !== null && input.hour !== undefined;
    // 시간을 모르면 정오로 두고 절기만 판단합니다.
    var localMin = dayCount * 1440 + (hasTime ? input.hour * 60 + (input.minute || 0) : 720);
    var utc = localMin - utcOffset(localMin);

    // 연주: 입춘 기준
    var sy = y;
    if (utc < termMinutes(y, 1)) sy = y - 1;
    var yearP = pillar(sy - 4);

    // 월주: 12절 기준. 소한 전이면 전년 대설(자월).
    var k = -1;
    for (var i = 11; i >= 0; i--) {
      if (utc >= termMinutes(y, i)) { k = i; break; }
    }
    if (k < 0) k = 11; // 소한 전: 전년 대설부터의 자월
    var monthBranch = mod(k + 1, 12); // 소한=축(1), 입춘=인(2) ... 대설=자(0)
    var fromYin = mod(monthBranch - 2, 12); // 인월부터 몇 번째 달
    var monthStem = mod(yearP.stem * 2 + 2 + fromYin, 10);
    var monthP = pillarOf(monthStem, monthBranch);

    // 일주·시주: 출생지 평균태양시(경도 15도 = 1시간) 기준
    var dayP, hourP = null, solar = null;
    if (hasTime) {
      var lon = input.longitude || 127;
      var lmt = utc + Math.round(lon * 4);
      var lmtDay = Math.floor(lmt / 1440);
      var lmtMin = mod(lmt, 1440);
      var dayForPillar = lmtDay;
      var stemDayForHour = lmtDay;
      if (lmtMin >= 23 * 60) {
        stemDayForHour = lmtDay + 1; // 23시 이후 자시는 다음 날 천간으로 시주를 세움
        if (!input.yajasi) dayForPillar = lmtDay + 1; // 기본: 자시 시작(23시)에 날짜가 바뀜
      }
      dayP = pillar(dayForPillar + 17); // 1970-01-01 = 신사(17)
      var hourBranch = Math.floor((lmtMin + 60) / 120) % 12;
      var dayStemForHour = mod(stemDayForHour + 17, 10);
      hourP = pillarOf(mod((dayStemForHour % 5) * 2 + hourBranch, 10), hourBranch);
      solar = { hour: Math.floor(lmtMin / 60), minute: lmtMin % 60, correction: lmt - localMin };
    } else {
      dayP = pillar(dayCount + 17);
    }

    var pillars = [yearP, monthP, dayP, hourP];
    var counts = [0, 0, 0, 0, 0];
    pillars.forEach(function (p) {
      if (!p) return;
      counts[STEM_ELEMENT[p.stem]]++;
      counts[BRANCH_ELEMENT[p.branch]]++;
    });
    return {
      year: yearP, month: monthP, day: dayP, hour: hourP,
      sajuYear: sy, animal: ANIMALS[yearP.branch], counts: counts, solar: solar,
      dayStem: dayP.stem, dayElement: STEM_ELEMENT[dayP.stem]
    };
  }

  // ---- 성향 질문 (보기 순서는 고정, e = 오행 번호) ---------------------------
  var QUESTIONS = [
    { q: "주말 오후, 갑자기 일정이 통째로 비었다.", a: [
      ["미뤄 둔 새 취미를 배우러 나간다", 0], ["혼자 영화나 책에 푹 빠진다", 4], ["친구들에게 연락해 번개를 잡는다", 1],
      ["밀린 집안일과 할 일을 하나씩 끝낸다", 3], ["집에서 뒹굴며 푹 쉰다", 2]] },
    { q: "팀 프로젝트에서 나는 주로", a: [
      ["분위기를 띄우고 발표를 맡는 사람", 1], ["일정과 완성도를 꼼꼼히 챙기는 사람", 3], ["아이디어를 내고 방향을 잡는 사람", 0],
      ["의견을 모으고 갈등을 중재하는 사람", 2], ["자료를 조사하고 전략을 짜는 사람", 4]] },
    { q: "친구가 고민을 털어놓을 때 나는", a: [
      ["끝까지 들어 주고 곁에 있어 준다", 2], ["같이 화내 주고 크게 공감한다", 1], ["상대 마음을 읽고 조용히 핵심을 건넨다", 4],
      ["앞으로 어떻게 할지 같이 계획을 세운다", 0], ["냉정하게 문제점을 짚어 준다", 3]] },
    { q: "가장 끌리는 여행은", a: [
      ["바다가 보이는 숙소에서 아무것도 안 하기", 4], ["처음 가 보는 곳 트레킹", 0], ["분 단위로 짠 알찬 일정", 3],
      ["축제와 맛집이 가득한 도시", 1], ["익숙한 단골 여행지에서 편하게 쉬기", 2]] },
    { q: "화가 났을 때 나는", a: [
      ["선을 긋고 단호하게 말한다", 3], ["일단 삼키고 오래 담아 둔다", 2], ["운동이나 산책으로 털어 낸다", 0],
      ["말없이 거리를 두고 생각한다", 4], ["바로 표현하고 금방 잊는다", 1]] },
    { q: "가장 듣고 싶은 칭찬은", a: [
      ["“너랑 있으면 즐거워”", 1], ["“너는 생각이 참 깊구나”", 4], ["“너 요즘 성장하는 게 보여”", 0],
      ["“역시 일 처리가 깔끔해”", 3], ["“너는 정말 믿음직해”", 2]] },
    { q: "예상 못 한 보너스가 생겼다.", a: [
      ["적금이나 안전한 곳에 넣어 둔다", 2], ["배움이나 자기계발에 투자한다", 0], ["정보를 모아 불릴 방법을 찾는다", 4],
      ["오래 쓸 좋은 물건 하나를 산다", 3], ["사람들과 맛있는 걸 먹고 경험에 쓴다", 1]] },
    { q: "나를 가장 닮은 순간은", a: [
      ["새싹이 돋는 봄 아침", 0], ["맑고 서늘한 가을 하늘", 3], ["쨍한 한여름 낮", 1],
      ["고요한 겨울밤", 4], ["노을 지는 환절기 저녁", 2]] },
    { q: "새로운 일을 시작할 때 나는", a: [
      ["기준과 목표부터 분명히 정한다", 3], ["주변에 알리고 열정적으로 달린다", 1], ["충분히 준비될 때까지 기다린다", 2],
      ["비슷한 사례를 찾아 흐름을 읽는다", 4], ["일단 시작하고 하면서 배운다", 0]] },
    { q: "단체 사진을 찍을 때 나는", a: [
      ["모두 잘 나왔는지 하나하나 챙긴다", 2], ["가운데서 제일 크게 웃는다", 1], ["끝자리에서 자연스럽게 서 있는다", 4],
      ["새로운 포즈를 제안한다", 0], ["각도와 구도를 따진다", 3]] }
  ];

  var data = JSON.parse(document.getElementById("saju-data").textContent);
  var TYPES = data.types, ELEMENTS = data.elements, RELATIONS = data.relations;
  var $ = function (id) { return document.getElementById(id); };
  var answers = [];
  var current = 0;
  var lastUrl = "";
  var lastInput = null;

  function track(action) {
    window.dataLayer = window.dataLayer || [];
    window.dataLayer.push({ event: "tool_use", tool: "saju-personality-test", action: action });
  }

  function show(id) {
    ["saju-intro", "saju-quiz", "saju-birth", "saju-result"].forEach(function (s) { $(s).hidden = s !== id; });
  }

  function esc(s) {
    return String(s).replace(/[&<>"]/g, function (c) { return { "&": "&amp;", "<": "&lt;", ">": "&gt;", "\"": "&quot;" }[c]; });
  }

  // ---- 질문 화면 ----------------------------------------------------------
  function renderQuestion() {
    var item = QUESTIONS[current];
    $("saju-qno").textContent = current + 1;
    $("saju-qtotal").textContent = QUESTIONS.length;
    $("saju-bar").style.width = (current / QUESTIONS.length * 100) + "%";
    $("saju-question").textContent = item.q;
    var box = $("saju-options");
    box.innerHTML = "";
    item.a.forEach(function (opt, i) {
      var b = document.createElement("button");
      b.type = "button";
      b.className = "saju-option" + (answers[current] === i ? " is-picked" : "");
      b.textContent = opt[0];
      b.addEventListener("click", function () { pick(i); });
      box.appendChild(b);
    });
    $("saju-back").hidden = current === 0;
    $("saju-question").focus({ preventScroll: true });
  }

  function pick(i) {
    answers[current] = i;
    if (current < QUESTIONS.length - 1) {
      current++;
      renderQuestion();
    } else {
      show("saju-birth");
      $("saju-birth-title").focus();
    }
  }

  function quizScores() {
    var s = [0, 0, 0, 0, 0];
    answers.forEach(function (a, qi) { s[QUESTIONS[qi].a[a][1]]++; });
    return s;
  }

  // 가장 많이 나온 기운. 같으면 마지막 세 문항에서 더 많이 고른 쪽, 그래도 같으면 일간 오행에 가까운 쪽.
  function topElement(scores, prefer) {
    var best = -1, bestKey = -1;
    for (var e = 0; e < 5; e++) {
      var late = 0;
      for (var qi = QUESTIONS.length - 3; qi < QUESTIONS.length; qi++) if (QUESTIONS[qi].a[answers[qi]][1] === e) late++;
      var key = scores[e] * 100 + late * 10 + (e === prefer ? 5 : 0);
      if (key > bestKey) { bestKey = key; best = e; }
    }
    return best;
  }

  function relationIndex(born, shown) {
    if (shown === born) return 0;
    if ((shown + 1) % 5 === born) return 1;
    if ((born + 1) % 5 === shown) return 2;
    if ((born + 2) % 5 === shown) return 3;
    return 4;
  }

  // 사주에서 가장 적은 오행. 같으면 일간을 생해 주는 오행부터.
  function weakest(counts, born) {
    var order = [(born + 4) % 5, born, (born + 1) % 5, (born + 2) % 5, (born + 3) % 5];
    var best = order[0];
    order.forEach(function (e) { if (counts[e] < counts[best]) best = e; });
    return best;
  }

  // ---- 생년월일 입력 --------------------------------------------------------
  function fillSelect(sel, from, to, suffix, selected) {
    for (var v = from; v <= to; v++) {
      var o = document.createElement("option");
      o.value = v;
      o.textContent = v + suffix;
      if (v === selected) o.selected = true;
      sel.appendChild(o);
    }
  }

  function setupBirth() {
    var thisYear = new Date().getFullYear();
    fillSelect($("saju-year"), TERM_FIRST + 1, Math.min(thisYear, TERM_LAST), "년", 1995);
    fillSelect($("saju-month"), 1, 12, "월", 1);
    fillSelect($("saju-hour"), 0, 23, "시", 12);
    for (var m = 0; m < 60; m += 5) {
      var o = document.createElement("option");
      o.value = m;
      o.textContent = m + "분";
      $("saju-minute").appendChild(o);
    }
    function days() {
      var y = +$("saju-year").value, mo = +$("saju-month").value, keep = +$("saju-day").value || 1;
      var n = new Date(Date.UTC(y, mo, 0)).getUTCDate();
      var Lunar = window.KoreanLunar, lunar = isLunar();
      // 음력: 그해 그 달(윤달 포함)의 길이, 윤달 체크는 그 달에 윤달이 있을 때만
      var hasLeap = lunar && Lunar.leapMonth(y) === mo;
      $("saju-leap-label").hidden = !hasLeap;
      if (!hasLeap) $("saju-leap").checked = false;
      $("saju-leap-name").textContent = "윤" + mo + "월";
      if (lunar) {
        n = 30;
        (Lunar.months(y) || []).forEach(function (m) {
          if (m.month === mo && m.leap === $("saju-leap").checked) n = m.days;
        });
      }
      $("saju-day").innerHTML = "";
      fillSelect($("saju-day"), 1, n, "일", Math.min(keep, n));
    }
    $("saju-year").addEventListener("change", days);
    $("saju-month").addEventListener("change", days);
    $("saju-leap").addEventListener("change", days);
    var calendars = document.querySelectorAll("input[name=saju-cal]");
    if (!window.KoreanLunar) calendars[1].parentNode.hidden = true;
    calendars.forEach(function (r) { r.addEventListener("change", days); });
    // ?d=YYYY-MM-DD from the birth certificate page prefills the birthday.
    var pre = /^(\d{4})-(\d{2})-(\d{2})$/.exec(new URLSearchParams(location.search).get("d") || "");
    if (pre && $("saju-year").querySelector("option[value=\"" + +pre[1] + "\"]") && +pre[2] >= 1 && +pre[2] <= 12) {
      $("saju-year").value = +pre[1];
      $("saju-month").value = +pre[2];
    }
    days();
    if (pre && $("saju-month").value === String(+pre[2]) && +pre[3] <= $("saju-day").options.length) $("saju-day").value = +pre[3];
    $("saju-unknown").addEventListener("change", function () {
      $("saju-hour").disabled = $("saju-minute").disabled = this.checked;
    });
  }

  function isLunar() {
    var checked = document.querySelector("input[name=saju-cal]:checked");
    return !!(checked && checked.value === "lunar" && window.KoreanLunar);
  }

  // ---- 결과 ---------------------------------------------------------------
  function cell(p, label) {
    if (!p) return "<td class=\"saju-empty\"><span class=\"saju-pillar-label\">" + label + "</span>?<br>?</td>";
    var se = STEM_ELEMENT[p.stem], be = BRANCH_ELEMENT[p.branch];
    return "<td><span class=\"saju-pillar-label\">" + label + "</span>" +
      "<span class=\"saju-char el-" + se + "\">" + p.hanja[0] + "<small>" + p.name[0] + "·" + ELEMENTS[se].name + "</small></span>" +
      "<span class=\"saju-char el-" + be + "\">" + p.hanja[1] + "<small>" + p.name[1] + "·" + ELEMENTS[be].name + "</small></span></td>";
  }

  function bars(values, total, title) {
    var html = "<div class=\"saju-bars\"><h4>" + title + "</h4>";
    values.forEach(function (v, e) {
      var pct = total ? Math.round(v / total * 100) : 0;
      html += "<div class=\"saju-bar-row\"><span class=\"saju-bar-name\">" + ELEMENTS[e].name + "(" + ELEMENTS[e].hanja + ")</span>" +
        "<span class=\"saju-bar-track\"><span class=\"saju-bar-fill el-bg-" + e + "\" style=\"width:" + pct + "%\"></span></span>" +
        "<span class=\"saju-bar-num\">" + v + "</span></div>";
    });
    return html + "</div>";
  }

  function showResult(s) {
    var t = TYPES[s.dayStem];
    var born = s.dayElement;
    var scores = quizScores();
    var shown = topElement(scores, born);
    var rel = RELATIONS[relationIndex(born, shown)];
    var lucky = ELEMENTS[weakest(s.counts, born)];
    var headline = ELEMENTS[shown].modifier + " " + t.nature;
    var total = s.counts.reduce(function (a, b) { return a + b; }, 0);
    lastUrl = location.origin + t.url + "?m=" + ELEMENTS[shown].slug;

    var html = "<div class=\"saju-card el-card-" + born + "\">" +
      "<p class=\"saju-card-kicker\">나의 사주 성격 유형</p>" +
      "<p class=\"saju-card-title\">" + esc(headline) + "</p>" +
      "<p class=\"saju-card-sub\">" + t.stem + ELEMENTS[born].name + "(" + t.hanja + ELEMENTS[born].hanja + ") 일간 · " + esc(t.title) +
      " × 지금은 " + ELEMENTS[shown].name + " 기운 · <strong>" + rel.name + "</strong></p>" +
      "<p class=\"saju-card-tags\">" + t.tags.map(function (x) { return "#" + esc(x); }).join(" ") + "</p>" +
      "<p>" + esc(t.tagline) + "</p></div>";

    html += "<h3>" + rel.name + "란?</h3><p>" + esc(rel.text) + "</p>";

    html += "<h3>나의 사주 원국 (만세력)</h3><div class=\"saju-table-wrap\"><table class=\"saju-pillars\"><tbody><tr>" +
      cell(s.hour, "시주") + cell(s.day, "일주") + cell(s.month, "월주") + cell(s.year, "년주") +
      "</tr></tbody></table></div>" +
      "<p class=\"muted\">" + s.sajuYear + "년생 기준 <strong>" + s.year.name + "년 " + s.animal + "띠</strong>, 일주는 <strong>" + s.day.name + "(" + s.day.hanja + ")일주</strong>입니다." +
      (s.solar ? " 출생지 태양시 " + String(s.solar.hour).padStart(2, "0") + ":" + String(s.solar.minute).padStart(2, "0") + " 기준(시계와 " + Math.abs(s.solar.correction) + "분 차이)." : " 태어난 시간을 몰라 시주는 비워 두었습니다.") + "</p>";

    html += "<h3>오행 균형: 타고난 나 vs 지금의 나</h3><div class=\"saju-bars-wrap\">" +
      bars(s.counts, total, "사주 " + total + "글자") + bars(scores, QUESTIONS.length, "테스트 답변 10개") + "</div>";

    html += "<h3>행운을 부르는 오행: " + lucky.name + "(" + lucky.hanja + ")</h3>" +
      "<p>사주에서 " + lucky.name + " 기운이 가장 적습니다(" + s.counts[ELEMENTS.indexOf(lucky)] + "개). 부족한 기운을 생활에서 채워 보세요.</p>" +
      "<dl class=\"saju-lucky\"><div><dt>행운 색</dt><dd><span class=\"saju-swatch\" style=\"background:" + lucky.color + "\"></span>" + lucky.color_name + "</dd></div>" +
      "<div><dt>방향</dt><dd>" + lucky.direction + "</dd></div><div><dt>숫자</dt><dd>" + lucky.numbers + "</dd></div>" +
      "<div><dt>계절</dt><dd>" + lucky.season + "</dd></div><div><dt>추천</dt><dd>" + lucky.lucky + "</dd></div></dl>";

    var li = function (xs) { return xs.map(function (x) { return "<li>" + esc(x) + "</li>"; }).join(""); };
    html += "<div class=\"saju-two\"><div><h3>강점</h3><ul>" + li(t.strengths) + "</ul></div>" +
      "<div><h3>약점</h3><ul>" + li(t.weaknesses) + "</ul></div></div>" +
      "<p>일·연애 스타일과 어울리는 직업은 <a href=\"" + esc(t.url + "?m=" + ELEMENTS[shown].slug) + "\">" + t.stem + ELEMENTS[born].name + " 유형 상세 페이지</a>에서 볼 수 있어요.</p>";

    html += "<h3>나와 잘 맞는 사람</h3><ul class=\"saju-matches\">" + t.matches.map(function (m) {
      return "<li><a href=\"" + TYPES.filter(function (x) { return x.slug === m.slug; })[0].url + "\"><strong>" + m.kind + "</strong> " + m.stem + " 일간 · " + esc(m.nature) + "</a><span>" + esc(m.text) + "</span></li>";
    }).join("") + "</ul>";

    // Same birthday, other originals (pages per visit).
    var box = $("saju-result").dataset, pad = function (n) { return String(n).padStart(2, "0"); };
    var md = pad(lastInput.month) + "-" + pad(lastInput.day);
    html += "<h3>같은 생일로 더 해 보기</h3><ul class=\"saju-next\">" +
      "<li><a href=\"" + box.jinxUrl + "day/" + md + "/\"><strong>" + lastInput.month + "월 " + lastInput.day + "일생의 증시 운</strong></a> 해마다 내 생일에 코스피가 몇 번 올랐을까</li>" +
      (lastInput.year >= 1965 ? "<li><a href=\"" + box.birthUrl + "?d=" + lastInput.year + "-" + md + "\"><strong>경제 출생증명서</strong></a> 태어난 달 1달러는 몇 원, 그때 1만원은 지금 얼마</li>" : "") +
      "</ul>";

    $("saju-output").innerHTML = html;
    $("saju-detail").href = t.url + "?m=" + ELEMENTS[shown].slug;
    $("saju-share-status").textContent = "";
    show("saju-result");
    $("saju-app").scrollIntoView({ behavior: "smooth", block: "start" });
    track("calculate");
  }

  // ---- 이벤트 연결 ----------------------------------------------------------
  setupBirth();
  $("saju-start").addEventListener("click", function () {
    answers = [];
    current = 0;
    show("saju-quiz");
    renderQuestion();
    track("start");
  });
  $("saju-back").addEventListener("click", function () {
    if (current > 0) { current--; renderQuestion(); }
  });
  $("saju-birth").addEventListener("submit", function (ev) {
    ev.preventDefault();
    var unknown = $("saju-unknown").checked;
    var y = +$("saju-year").value, mo = +$("saju-month").value, d = +$("saju-day").value, lunarNote = "";
    if (isLunar()) {
      var leap = $("saju-leap").checked, solar = window.KoreanLunar.toSolar(y, mo, d, leap);
      if (!solar) { $("saju-error").textContent = "음력 " + y + "년 " + (leap ? "윤" : "") + mo + "월에는 " + d + "일이 없습니다."; return; }
      lunarNote = "음력 " + y + "년 " + (leap ? "윤" : "") + mo + "월 " + d + "일은 양력 " + solar.year + "년 " + solar.month + "월 " + solar.day + "일입니다. 사주는 양력 날짜와 절기로 계산했습니다.";
      y = solar.year; mo = solar.month; d = solar.day;
    }
    var input = {
      year: y, month: mo, day: d,
      hour: unknown ? null : +$("saju-hour").value, minute: unknown ? 0 : +$("saju-minute").value,
      longitude: +$("saju-place").value, yajasi: $("saju-yajasi").checked
    };
    lastInput = input;
    var s = compute(input);
    if (!s) { $("saju-error").textContent = "1901년부터 2100년 사이의 날짜를 입력해 주세요."; return; }
    $("saju-error").textContent = "";
    showResult(s);
    if (lunarNote) {
      var note = document.createElement("p");
      note.className = "muted saju-lunar-note";
      note.textContent = lunarNote;
      $("saju-output").insertBefore(note, $("saju-output").firstChild);
    }
  });
  $("saju-retry").addEventListener("click", function () {
    show("saju-intro");
    $("saju-app").scrollIntoView({ block: "start" });
  });
  $("saju-copy").addEventListener("click", function () {
    var done = function () { $("saju-share-status").textContent = "링크를 복사했습니다. 카카오톡이나 메시지에 붙여 넣으세요."; };
    if (navigator.clipboard) navigator.clipboard.writeText(lastUrl).then(done, function () { $("saju-share-status").textContent = lastUrl; });
    else $("saju-share-status").textContent = lastUrl;
    track("share");
  });
  $("saju-share").addEventListener("click", function () {
    var title = $("saju-output").querySelector(".saju-card-title").textContent;
    if (navigator.share) {
      navigator.share({ title: "나는 '" + title + "' 유형", text: "사주 성격 테스트 결과: " + title, url: lastUrl }).catch(function () {});
    } else {
      $("saju-copy").click();
      return;
    }
    track("share");
  });
})();
