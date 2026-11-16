//! Typed calls into Java: the JNI descriptor is derived from the argument and return types, so a
//! call is one line instead of ten, and a typo can't hide in a hand-written descriptor.
//!
//! ```no_run
//! # #![allow(unused, unused_imports, unused_mut, unused_variables, dead_code)]
//! # use deltaui::prelude::*;
//! # use deltaui::*;
//! # fn main() { let _ = {
//! use deltaui::android::calls::{activity, class};
//!
//! let granted: bool = activity().call_bool("launcherHasCalendar", ()).unwrap_or(false);
//! let rows: Vec<String> = activity().call_strings("launcherSystemInfo", ()).unwrap_or_default();
//! activity().call_void("launcherOpen", ("package.name", 3, true));
//!
//! // A static method of a helper class (the activity is passed as the first argument):
//! let cuts = class("dev.hibas.deltaui.DeltauiGeometry").call_strings("cutouts", ());
//! # }; }
//! ```
//!
//! Arguments are tuples of `&str`, `String`, `bool`, `i32`, `i64`, `f64`; returns are `()`,
//! `bool`, `i32`, `i64`, `f64`, `String`, `Vec<String>`, `Vec<u8>` and `Option<_>` of the object
//! types (a method that may return `null`). Every call returns `None` when it fails (no
//! activity yet, the method is missing, Java threw); the Java exception is printed to the log.
//!
//! Returning flat `String[]` records (`kind, slot, level, ...`) and parsing them in Rust with
//! [`as_chunks`](slice::as_chunks) keeps the Java side simple; [`call_strings`](Activity::call_strings)
//! is made for it.
//!
//! **Checking that the Java methods exist.** A call to a method that is missing or has other
//! parameter types fails when it runs. `check_jni.py` (next to the Java sources of this crate)
//! lists the method names your Rust code calls and reports those the compiled classes lack; run
//! it in CI after the APK build.

use jni::JNIEnv;
use jni::objects::{JByteArray, JClass, JObject, JObjectArray, JString, JValue, JValueOwned};

/// One argument value, owned until the call.
pub enum ArgValue<'l> {
    /// A Java object (a string).
    Object(JObject<'l>),
    /// `int`.
    Int(i32),
    /// `long`.
    Long(i64),
    /// `boolean`.
    Bool(bool),
    /// `double`.
    Double(f64),
}

impl ArgValue<'_> {
    fn value(&self) -> JValue<'_, '_> {
        match self {
            ArgValue::Object(o) => JValue::Object(o),
            ArgValue::Int(i) => JValue::Int(*i),
            ArgValue::Long(l) => JValue::Long(*l),
            ArgValue::Bool(b) => JValue::Bool(u8::from(*b)),
            ArgValue::Double(d) => JValue::Double(*d),
        }
    }
}

/// A type that can be passed to Java.
pub trait JniArg {
    /// The JNI type descriptor of the Java parameter.
    const DESCRIPTOR: &'static str;
    /// The value for the call.
    fn to_value<'l>(&self, env: &mut JNIEnv<'l>) -> jni::errors::Result<ArgValue<'l>>;
}

impl JniArg for &str {
    const DESCRIPTOR: &'static str = "Ljava/lang/String;";
    fn to_value<'l>(&self, env: &mut JNIEnv<'l>) -> jni::errors::Result<ArgValue<'l>> {
        Ok(ArgValue::Object(env.new_string(*self)?.into()))
    }
}

impl JniArg for String {
    const DESCRIPTOR: &'static str = "Ljava/lang/String;";
    fn to_value<'l>(&self, env: &mut JNIEnv<'l>) -> jni::errors::Result<ArgValue<'l>> {
        self.as_str().to_value(env)
    }
}

impl JniArg for i32 {
    const DESCRIPTOR: &'static str = "I";
    fn to_value<'l>(&self, _: &mut JNIEnv<'l>) -> jni::errors::Result<ArgValue<'l>> {
        Ok(ArgValue::Int(*self))
    }
}

impl JniArg for i64 {
    const DESCRIPTOR: &'static str = "J";
    fn to_value<'l>(&self, _: &mut JNIEnv<'l>) -> jni::errors::Result<ArgValue<'l>> {
        Ok(ArgValue::Long(*self))
    }
}

impl JniArg for bool {
    const DESCRIPTOR: &'static str = "Z";
    fn to_value<'l>(&self, _: &mut JNIEnv<'l>) -> jni::errors::Result<ArgValue<'l>> {
        Ok(ArgValue::Bool(*self))
    }
}

impl JniArg for f64 {
    const DESCRIPTOR: &'static str = "D";
    fn to_value<'l>(&self, _: &mut JNIEnv<'l>) -> jni::errors::Result<ArgValue<'l>> {
        Ok(ArgValue::Double(*self))
    }
}

/// A tuple of [`JniArg`]s (up to four).
pub trait JniArgs {
    /// The parameter part of the descriptor, without parentheses.
    fn descriptor() -> String;
    /// The values for the call.
    fn values<'l>(&self, env: &mut JNIEnv<'l>) -> jni::errors::Result<Vec<ArgValue<'l>>>;
}

macro_rules! tuple_args {
    ($($name:ident $idx:tt),*) => {
        impl<$($name: JniArg),*> JniArgs for ($($name,)*) {
            #[allow(unused_mut)]
            fn descriptor() -> String {
                let mut d = String::new();
                $(d.push_str($name::DESCRIPTOR);)*
                d
            }
            #[allow(unused_variables)]
            fn values<'l>(&self, env: &mut JNIEnv<'l>) -> jni::errors::Result<Vec<ArgValue<'l>>> {
                Ok(vec![$(self.$idx.to_value(env)?),*])
            }
        }
    };
}
tuple_args!();
tuple_args!(A 0);
tuple_args!(A 0, B 1);
tuple_args!(A 0, B 1, C 2);
tuple_args!(A 0, B 1, C 2, D 3);

/// A type that Java can return.
pub trait JniReturn: Sized {
    /// The JNI type descriptor of the Java return type.
    const DESCRIPTOR: &'static str;
    /// Converts what the call returned.
    fn from_value(env: &mut JNIEnv<'_>, value: JValueOwned<'_>) -> jni::errors::Result<Self>;
}

impl JniReturn for () {
    const DESCRIPTOR: &'static str = "V";
    fn from_value(_: &mut JNIEnv<'_>, value: JValueOwned<'_>) -> jni::errors::Result<Self> {
        value.v()
    }
}

impl JniReturn for bool {
    const DESCRIPTOR: &'static str = "Z";
    fn from_value(_: &mut JNIEnv<'_>, value: JValueOwned<'_>) -> jni::errors::Result<Self> {
        value.z()
    }
}

impl JniReturn for i32 {
    const DESCRIPTOR: &'static str = "I";
    fn from_value(_: &mut JNIEnv<'_>, value: JValueOwned<'_>) -> jni::errors::Result<Self> {
        value.i()
    }
}

impl JniReturn for i64 {
    const DESCRIPTOR: &'static str = "J";
    fn from_value(_: &mut JNIEnv<'_>, value: JValueOwned<'_>) -> jni::errors::Result<Self> {
        value.j()
    }
}

impl JniReturn for f64 {
    const DESCRIPTOR: &'static str = "D";
    fn from_value(_: &mut JNIEnv<'_>, value: JValueOwned<'_>) -> jni::errors::Result<Self> {
        value.d()
    }
}

impl JniReturn for String {
    const DESCRIPTOR: &'static str = "Ljava/lang/String;";
    fn from_value(env: &mut JNIEnv<'_>, value: JValueOwned<'_>) -> jni::errors::Result<Self> {
        let object = value.l()?;
        if object.is_null() {
            return Ok(String::new());
        }
        Ok(env.get_string(&JString::from(object))?.into())
    }
}

impl JniReturn for Vec<String> {
    const DESCRIPTOR: &'static str = "[Ljava/lang/String;";
    fn from_value(env: &mut JNIEnv<'_>, value: JValueOwned<'_>) -> jni::errors::Result<Self> {
        let object = value.l()?;
        if object.is_null() {
            return Ok(Vec::new());
        }
        let array = JObjectArray::from(object);
        let len = env.get_array_length(&array)?;
        let mut out = Vec::with_capacity(len as usize);
        for i in 0..len {
            let item = env.get_object_array_element(&array, i)?;
            out.push(if item.is_null() {
                String::new()
            } else {
                env.get_string(&JString::from(item))?.into()
            });
        }
        Ok(out)
    }
}

impl JniReturn for Vec<u8> {
    const DESCRIPTOR: &'static str = "[B";
    fn from_value(env: &mut JNIEnv<'_>, value: JValueOwned<'_>) -> jni::errors::Result<Self> {
        let object = value.l()?;
        if object.is_null() {
            return Err(jni::errors::Error::NullPtr("byte array"));
        }
        env.convert_byte_array(JByteArray::from(object))
    }
}

/// For a method that may return `null`: `None` then. Use it for object return types
/// (`Option<Vec<u8>>`, `Option<String>`).
impl<T: JniReturn> JniReturn for Option<T> {
    const DESCRIPTOR: &'static str = T::DESCRIPTOR;
    fn from_value(env: &mut JNIEnv<'_>, value: JValueOwned<'_>) -> jni::errors::Result<Self> {
        if let JValueOwned::Object(o) = &value
            && o.is_null()
        {
            return Ok(None);
        }
        T::from_value(env, value).map(Some)
    }
}

/// The activity: its public methods are called by name.
#[derive(Clone, Copy, Debug)]
pub struct Activity;

/// The activity, for [typed calls](self).
pub fn activity() -> Activity {
    Activity
}

/// Prints the pending Java exception (to the log) before the error is cleared.
fn report(env: &mut JNIEnv<'_>, what: &str, error: &jni::errors::Error) {
    tracing::warn!("java call {what} failed: {error}");
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
    }
}

impl Activity {
    /// Calls the instance method `method` of the activity (a public method of your activity
    /// class or of `DeltauiActivity`). `None` if it fails.
    pub fn call<R: JniReturn>(&self, method: &str, args: impl JniArgs) -> Option<R> {
        let signature = format!("({}){}", <_ as JniArgsDescriptor>::of(&args), R::DESCRIPTOR);
        super::with_activity(|env, activity| {
            let result = (|| {
                let values = args.values(env)?;
                let jvalues: Vec<JValue<'_, '_>> = values.iter().map(ArgValue::value).collect();
                let value = env.call_method(activity, method, &signature, &jvalues)?;
                R::from_value(env, value)
            })();
            if let Err(e) = &result {
                report(env, method, e);
            }
            result
        })
    }

    /// A `void` method.
    pub fn call_void(&self, method: &str, args: impl JniArgs) -> Option<()> {
        self.call(method, args)
    }

    /// A `boolean` method.
    pub fn call_bool(&self, method: &str, args: impl JniArgs) -> Option<bool> {
        self.call(method, args)
    }

    /// An `int` method.
    pub fn call_int(&self, method: &str, args: impl JniArgs) -> Option<i32> {
        self.call(method, args)
    }

    /// A `String` method (`null` reads as an empty string).
    pub fn call_string(&self, method: &str, args: impl JniArgs) -> Option<String> {
        self.call(method, args)
    }

    /// A `String[]` method (`null` reads as an empty list).
    pub fn call_strings(&self, method: &str, args: impl JniArgs) -> Option<Vec<String>> {
        self.call(method, args)
    }

    /// A `byte[]` method; `None` also when it returns `null`.
    pub fn call_bytes(&self, method: &str, args: impl JniArgs) -> Option<Vec<u8>> {
        self.call(method, args)
    }
}

/// Describes the arguments' types (the method of [`JniArgs`] takes no value, so this goes
/// through a reference).
trait JniArgsDescriptor {
    fn of(&self) -> String;
}

impl<T: JniArgs> JniArgsDescriptor for T {
    fn of(&self) -> String {
        T::descriptor()
    }
}

/// A Java class with static helper methods that take the activity as their first parameter
/// (`public static String[] info(Activity activity, ...)`), like the helpers deltaui ships.
#[derive(Clone, Copy, Debug)]
pub struct JavaClass(&'static str);

/// The class `name` (dotted, like `dev.hibas.deltaui.DeltauiGeometry`), looked up through the
/// activity's class loader.
pub fn class(name: &'static str) -> JavaClass {
    JavaClass(name)
}

/// Finds an app class by name: threads attached from Rust only see the system's classes, so
/// the activity's own class loader does the lookup.
pub(crate) fn find_class<'l>(
    env: &mut JNIEnv<'l>,
    activity: &JObject<'_>,
    name: &str,
) -> jni::errors::Result<JClass<'l>> {
    let loader = env
        .call_method(activity, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
        .l()?;
    let jname = env.new_string(name)?;
    let class = env
        .call_method(
            &loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&jname)],
        )?
        .l()?;
    Ok(JClass::from(class))
}

impl JavaClass {
    /// Calls the static method `method(activity, args...)`. `None` if it fails.
    pub fn call<R: JniReturn>(&self, method: &str, args: impl JniArgs) -> Option<R> {
        let signature = format!(
            "(Landroid/app/Activity;{}){}",
            <_ as JniArgsDescriptor>::of(&args),
            R::DESCRIPTOR
        );
        super::with_activity(|env, activity| {
            let result = (|| {
                let class = find_class(env, activity, self.0)?;
                let values = args.values(env)?;
                let mut jvalues: Vec<JValue<'_, '_>> = vec![JValue::Object(activity)];
                jvalues.extend(values.iter().map(ArgValue::value));
                let value = env.call_static_method(&class, method, &signature, &jvalues)?;
                R::from_value(env, value)
            })();
            if let Err(e) = &result {
                report(env, &format!("{}.{method}", self.0), e);
            }
            result
        })
    }

    /// A `void` method.
    pub fn call_void(&self, method: &str, args: impl JniArgs) -> Option<()> {
        self.call(method, args)
    }

    /// A `boolean` method.
    pub fn call_bool(&self, method: &str, args: impl JniArgs) -> Option<bool> {
        self.call(method, args)
    }

    /// A `String` method (`null` reads as an empty string).
    pub fn call_string(&self, method: &str, args: impl JniArgs) -> Option<String> {
        self.call(method, args)
    }

    /// A `String[]` method (`null` reads as an empty list).
    pub fn call_strings(&self, method: &str, args: impl JniArgs) -> Option<Vec<String>> {
        self.call(method, args)
    }

    /// A `byte[]` method; `None` also when it returns `null`.
    pub fn call_bytes(&self, method: &str, args: impl JniArgs) -> Option<Vec<u8>> {
        self.call(method, args)
    }
}
