use mdcore::languages::named;
use mdcore::model::Syntax;
use mdcore::outline::{Place, code, headings};

/// The names, with two spaces for each level.
fn shown(places: &[Place]) -> String {
    places.iter().map(|place| format!("{}{}\n", "  ".repeat(place.depth), place.name)).collect()
}

fn check(language: &str, text: &str, want: &[&str]) {
    for text in [text.to_string(), text.replace('\n', "\r\n")] {
        let places = code(named(language).unwrap(), &text, |_| true);
        let want: String = want.iter().map(|line| format!("{line}\n")).collect();
        assert_eq!(shown(&places), want, "{language}");
        for place in &places {
            let before = text[..place.at].trim_end_matches([' ', '\t']);
            assert!(before.is_empty() || before.ends_with('\n'));
        }
    }
}

#[test]
fn headings_are_below_those_that_are_further_out() {
    let text = r"# One

text

## Two *and* `code`

#### Four

Two
lines
===

```
# no
```

> ## Quoted

#
";
    let places = headings(text, Syntax::default());
    assert_eq!(shown(&places), r"One
  Two and code
    Four
Two lines
  Quoted
");
    let starts: Vec<&str> = places.iter().map(|place| &text[place.at..place.at + 3]).collect();
    assert_eq!(starts, ["# O", "## ", "###", "Two", "## "]);
}

#[test]
fn front_matter_is_no_heading() {
    assert_eq!(shown(&headings(r"---
title: A
---

# B
", Syntax::default())), "B\n");
}

#[test]
fn the_first_heading_can_be_a_deep_one() {
    assert_eq!(shown(&headings(r"### A
## B
### C
# D
", Syntax::default())), r"A
B
  C
D
");
}

#[test]
fn what_is_in_comments_is_left_out() {
    let text = r"fn a() {}
// fn b() {}
fn c() {}
";
    let at = text.find("//").unwrap();
    let places = code(named("Rust").unwrap(), text, |place| place != at + 3 && place != at);
    assert_eq!(shown(&places), "a()\nc()\n");
}

#[test]
fn rust() {
    let text = r#"pub struct A<T> {
    a: T,
}

impl<T: Copy> Display for A<T> {
    pub(crate) const fn new(a: T) -> Self {
        call(a)
    }
    async fn go(&self);
}
impl A<u8> {
}
mod tests {
    #[test]
    fn one() {}
}
macro_rules! m {
}
pub trait B {}
pub(super) enum C {}
extern "C" fn d() {}
let f = fn_name(a);
type E = u8;
use a::b;
"#;
    let want = [
        "A", "impl Display for A<T>", "  new()", "  go()", "impl A<u8>", "tests", "  one()", "m", "B", "C", "d()", "E",
    ];
    check("Rust", text, &want);
}

#[test]
fn python_and_others_with_words() {
    let text = r"import a

@deco
class A(B):
    def __init__(self):
        pass

    async def go(self):
        def inner():
            pass

def main():
    default = 1
    defer(a)
";
    check("Python", text, &["A", "  __init__()", "  go()", "    inner()", "main()"]);
    check("Ruby", r"module A
  class B < C
    def self.x?(a)
    end
    def y=(b)
    end
    class << self
",
        &["A", "  B", "    self.x?()", "    y=()"]);
    check("Lua", r"local function a()
end
function M.b:c()
end
M.d = function(x)
end
local e = 1
",
        &["a()", "M.b:c()", "M.d()"]);
    check("Go", r"type A struct {
}

func (a *A) Go(x int) error {
}
func main() {
	func() {}()
}
func F[T any](x T) {}
",
        &["A", "A.Go()", "main()", "F()"]);
    check("PHP", r"<?php
namespace App\Models;
final class A extends B {
    public static function x(): int {
    }
    $f = function () {};
}
",
        &["App\\Models", "A", "  x()"]);
    check("Kotlin", r"data class A(val b: Int)
object B {
    override fun <T> c(a: T) {}
    private suspend fun String.d() = 1
}
val x = object : Y {}
",
        &["A", "B", "  c()", "  String.d()"]);
    check("Swift", r"public final class A: B {
    func c(_ a: Int) {}
}
extension A {}
",
        &["A", "  c()", "A"]);
    check("PowerShell", r"Function Get-It {
}
filter x {}
",
        &["Get-It()", "x()"]);
    check("Visual Basic", r"Public Class A
    Private Sub B()
    End Sub
End Class
",
        &["A", "  B()"]);
    check("Pascal", r"unit A;
procedure TFoo.Bar(x: Integer);
begin
end;
",
        &["A", "TFoo.Bar()"]);
    check("Shell", r#"function a {
}
b-c() {
}
d ()
{
}
echo "x()"
e=$(f)
"#,
        &["a()", "b-c()", "d()"]);
    check("Perl", r"package A::B;
sub new {
}
",
        &["A::B", "new()"]);
    check("Zig", r"const A = struct {
    pub fn b(x: u8) void {}
};
const c = 1;
",
        &["A", "  b()"]);
    check("Haskell", r"module A where
data B = C
add :: Int -> Int
add x = x
",
        &["A", "B", "add()"]);
    check("R", r"a.b <- function(x) {
}
c = function(y) y
d <- 1
",
        &["a.b()", "c()"]);
}

#[test]
fn javascript() {
    let text = r"import a from 'a';

export default async function main(a, b) {
  if (a) {
  }
  for (const x of y) {
  }
  const go = (x) => {
  };
}
export class A extends B {
  #n = 1;
  constructor(a) {
    super(a);
  }
  static async load(id) {
    return new Map();
  }
  get size() {
  }
  on = () => {};
}
const App = ({ a, b }) => (
  a
);
const One = x => x;
let n = (1 + 2);
const list = a.map((b) => b);
exports.run = function () {
};
const o = {
  key: function () {},
  other(a) {
  },
};
run(function () {
});
function* gen() {}
while (a) {
}
const M = React.memo(function X() {});
";
    let want = [
        "main()", "  go()", "A", "  constructor()", "  load()", "  size()", "  on()", "App()", "One()", "exports.run()",
        "key()", "other()", "gen()", "M()",
    ];
    check("JavaScript", text, &want);
}

#[test]
fn typescript() {
    let text = r"interface Props {
  onChange: (a: string) => void;
  run(a: string): void;
}
type Id = string;
export enum E { A }
export const App: React.FC<Props> = ({ a }): Element => {
  type;
};
class A {
  private async go<T>(a: T): Promise<{ a: T }> {
  }
  abstract x(): void;
}
declare module 'x' {
}
export default function <T>() {}
";
    check("TypeScript", text, &["Props", "Id", "E", "App()", "A", "  go()"]);
}

#[test]
fn the_family_of_c() {
    let text = r"#include <a>
#define X(a) \
  a
struct foo {
  int a;
};
struct foo *make(int a);
static struct foo *make(int a)
{
  if (a) {
    return call(a);
  }
  else if (b) {
  }
  call(a);
  int x = f(1);
}
enum e { A };
unsigned long long big(void) {
}
struct foo x = { 1 };
typedef struct bar {
} bar;
FOREACH(x) {
}
int many(int a,
         int b) {
}
";
    check("C", text, &["foo", "make()", "e", "big()", "bar", "many()"]);
    let text = r"namespace a::b {
class EXPORT Foo final : public Bar {
public:
  Foo(int a) : a_(a), b_{1} {}
  Foo(int a, int b) : a_(a),
    b_(b) {
  }
  ~Foo() override = default;
  bool operator==(const Foo &o) const { return true; }
  virtual void no() = 0;
};
class Later;
Foo::Foo() noexcept {
}
std::vector<int> Foo::list(int a) const {
}
enum class E : int { A };
}
";
    check("C++", text, &["a::b", "Foo", "  Foo()", "  Foo()", "  operator==()", "Foo::Foo()", "Foo::list()", "E"]);
    let text = r"namespace A.B;

public sealed class C<T> : D
{
    public C(int a)
        : base(a)
    {
        using (var x = y())
        {
        }
        foreach (var z in q)
        {
        }
    }
    public int Two(int a) => a * 2;
    public int Size { get; set; }
    protected override async Task<List<int>> Go<T>(int a)
    {
        await Task.Run(() => { });
    }
}
public record R(int A);
";
    check("C#", text, &["A.B", "C", "  C()", "  Two()", "  Go()", "R"]);
    let text = r#"public class A {
    @Override public void a(int b) throws C, D {
        new Thread(r) {
        };
        System.out.println("a");
        try {
        } catch (E e) {
        }
    }
    abstract int b();
    A() {
    }
}
"#;
    check("Java", text, &["A", "  a()", "  A()"]);
    check("Dart", r"class A extends B {
  const A({super.key});
  @override
  Widget build(Context c) {
    return Text('a');
  }
  int get x => 1;
  int two(int a) => a;
}
void main() {
  run(() {
  });
}
",
        &["A", "  build()", "  two()", "main()"]);
}

#[test]
fn other_files_have_their_own_parts() {
    check("CSS", r":root {
  --a: 1;
}
.a:hover,
.b > c {
}
@media (x) {
  .d { color: red }
}
@keyframes k {
  from {
  }
  50% {
  }
}
",
        &[":root", ".b > c", "@media (x)", "  .d", "@keyframes k"]);
    check("TOML", r"a = 1
[one]
b = [
]
[[two.three]]
",
        &["one", "two.three"]);
    check("INI", r"[A b]
x=1
; c
",
        &["A b"]);
    check("Makefile", r"CC := gcc
.PHONY: all
all: a b
	gcc x: y
%.o: %.c
",
        &["all", "%.o"]);
    check("Batch", r"@echo off
:: no
:start
goto start
",
        &["start"]);
    check("SQL", r"create or replace view a.b as select 1;
CREATE TABLE IF NOT EXISTS `c` (
  id int
);
select * from t;
CREATE UNIQUE INDEX i ON c (id);
",
        &["a.b", "c", "i"]);
    check("LaTeX", r"\section{One}
\subsection*{Two \emph{a}}
text
\section{Three}
",
        &["One", "  Two \\emph{a}", "Three"]);
    check("JSON", r#"{
  "a": 1,
  "b": {
    "c": 2,
    "d": {
    }
  },
  "e": [
  ]
}
"#,
        &["a", "b", "  d", "e"]);
    check("YAML", r#"a: 1
b:
  c:
    d:
      e: 1
  f: 2
- g: 1
"h i": 2
http://x
"#,
        &["a", "b", "  c", "h i"]);
    check("HTML", r#"<body>
<h1 class="a">One <b>two</b></h1>
<h2>Three</h2>
<p>function of time</p>
<script>
function go() {
}
</script>
"#,
        &["One two", "  Three", "go()"]);
    check("CMake", r"function(add_it a)
endfunction()
add_library(b)
",
        &["add_it()"]);
    check("Dockerfile", "FROM a AS b\nRUN c\n",
        &["FROM a AS b"]);
    check("Diff", r"--- a/x
+++ b/y z
@@ -1 +1 @@
+++i
",
        &["y z"]);
    check("XML", r"<a>
<b/>
</a>
",
        &[]);
}

#[test]
fn other_ways_to_write_functions() {
    check("C#", "class A {\n    public static (int X, int Y) Size() {\n    }\n}\npublic record struct P(int X);\n",
        &["A", "  Size()", "P"]);
    check("C++", "std::function<void(int)> make() {\n}\ntemplate <class T> class Foo {\n  Foo(Foo&& o) noexcept {\n  }\n\
\x20 operator bool() const {\n  }\n};\nextern \"C\" void f() {\n}\n  - (float)w * 0.5f;\nint x() {\n}\n",
        &["make()", "Foo", "  Foo()", "  operator bool()", "f()", "x()"]);
    check("C", "static __attribute__((noinline)) void slow(void) {\n  each_entry(p, head) {\n  }\n}\nmain(void) {\n}\n\
typedef struct {\n  int a;\n} Late;\n", &["slow()", "main()", "Late"]);
    check("Swift", "class A {\n    override class func setUp() {\n    }\n    class var b = 1\n}\n", &["A", "  setUp()"]);
    check("Kotlin", "fun <T> List<T>.second() {\n}\nfun interface X {\n}\nenum class Color {\n}\n\
@Test fun `a b`() {\n}\n",
        &["List.second()", "X", "Color", "a b()"]);
    check("Java", "class A {\n  @Get(\"/x\") public String a() {\n    String s = b\n\
+ (x ? \"b\" : \"c\") + \"d\";\n  }\n  A() throws B {\n  }\n}\n", &["A", "  a()", "  A()"]);
    check("Objective-C", "@implementation A\n- (void)go:(int)a {\n}\n+ (id)made {\n}\n", &["A", "go()", "made()"]);
    check("Dart", "class A {\n  A.of(int a) {\n  }\n  factory A.from(Map m) => A();\n}\n",
        &["A", "  A.of()", "  A.from()"]);
    check("Zig", "test \"adds\" {\n}\n", &["test \"adds\""]);
    check("HTML", "<header><h1>One</h1></header>\n", &["One"]);
}

#[test]
fn text_at_the_left_in_a_string_ends_nothing() {
    let text = "class A:\n    def f(self):\n        \"\"\"one\ntwo\n\"\"\"\n    def g(self):\n        pass\n";
    let inside = text.find("one").unwrap()..text.find("\"\"\"\n    def g").unwrap();
    let places = code(named("Python").unwrap(), text, |at| !inside.contains(&at));
    assert_eq!(shown(&places), "A\n  f()\n  g()\n");
}

#[test]
fn names_after_very_many_other_lines_are_found() {
    let inner = "    \"b\": 1,\n".repeat(30_000);
    check("JSON", &format!("{{\n  \"a\": {{\n{inner}  }},\n  \"c\": 1\n}}\n"), &["a", "c"]);
    let text = format!("class A:\n    pass\n{}def b():\n    pass\n", "x = 1\n".repeat(30_000));
    check("Python", &text, &["A", "b()"]);
}

#[test]
fn odd_text_does_no_harm() {
    let odd = [
        "(", ")", "a(", "fn", "fn ", "class", "impl<", "\\section{", "\"", "\"a", "x = (", "=>", "function*",
        "é(ü) {", "ü é(", "[", "[[", ":",
        "@", "<h1", "<h1>", "<h1>é", "struct",
        "template<", "operator", "operator(", "a<b>(c) {", ">(", "::(", "- (", "- (void)é {", "pub(", "pub(é fn a",
    ];
    for language in mdcore::languages::LANGUAGES {
        for one in odd {
            for other in odd {
                let _ = code(language, &format!("{one}\n{other}{one} {other}"), |_| true);
            }
        }
    }
}

#[test]
fn a_very_long_line_does_no_harm() {
    let ends = [
        "(a) {", " = (a) => {", ": (a) => {", ": T = (a) => {", " = function(a) {", "<T>(a) {", " {", "::b(a) {", "(",
        " =",
    ];
    // Around the length that is looked through, also with letters of more than one byte.
    for len in [1999, 2600] {
        for letter in ["a", "é", "a ", "é, "] {
            let long = letter.repeat(len / letter.len() + 1);
            for language in mdcore::languages::LANGUAGES {
                for start in ["", "class ", "struct ", "func (", "int ", "const ", "pub(", "- ("] {
                    for end in ends {
                        let _ = code(language, &format!("{start}{long}{end}\n}}\n"), |_| true);
                    }
                }
            }
        }
    }
    let name = "b".repeat(3000);
    let places = code(named("C").unwrap(), &format!("int {name}(int a) {{\n}}\n"), |_| true);
    assert_eq!(places.len(), 1);
}

#[test]
fn a_long_file_does_not_take_long() {
    let start = std::time::Instant::now();
    let lines = [
        ("C++", "int a(int b, (((("), ("JavaScript", "a = (((((("), ("C", "aaaa aaaa aaaa aaaa(b) c"),
        ("Rust", "fn a() {}"),
    ];
    for (name, line) in lines {
        code(named(name).unwrap(), &format!("{line}\n").repeat(5_000), |_| true);
        code(named(name).unwrap(), &line.repeat(100_000), |_| true);
    }
    assert!(start.elapsed().as_secs() < 8, "{:?}", start.elapsed());
}
