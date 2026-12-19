import soundfile as sf
from kokoro_onnx import Kokoro
k = Kokoro("kokoro-v1.0.onnx", "voices-v1.0.bin")
lines = {
 "services-a": "Coming from Spring Boot? Dovy has the same building blocks: dependency injection, repositories, relations like Hibernate, transactions, typed configuration, and mappers like MapStruct.",
 "services-a2": "The compiler generates all of it, so there is no container and no reflection at run time.",
 "services-b": "A service lists what it needs in its constructor, and the compiler wires it. A repository method's name becomes SQL, checked against your schema.",
 "services-b2": "Relations load only what you ask for: no hidden queries, no N plus one. And a field left out of a mapping is a compile error.",
 "services-m": "Coming from Spring Boot? Dependency injection, repositories, relations, transactions and mappers are all here, generated when you compile, with no reflection at run time.",
}
for name, text in lines.items():
    s, r = k.create(text, voice="af_heart", speed=1.0, lang="en-us")
    sf.write(f"{name}.wav", s, r); print(name, round(len(s)/r, 2))
